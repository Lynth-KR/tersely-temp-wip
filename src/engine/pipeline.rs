// SPDX-License-Identifier: MIT
//! This file streams candidate files across parser workers and runs batched Vale and rule execution.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;

use rayon::prelude::*;

use crate::comments::extract::{comments_of, readable};
use crate::config::{Config, Resolver, RuleFilter};
use crate::diagnostic::{Finding, PathFinding, with_severity};
use crate::document::{Segment, View, ensure_placeable};
use crate::error::Result;
use crate::markdown;
use crate::paths::matches;
use crate::rules::needs_vale;
use crate::vale::{ValeDoc, ValePool, absorb};

use super::file::{Source, classify_source, markdown_findings, source_findings};

// The chunks bound the files and the prose in memory, and the rules start before the whole group parses.
const CHUNK_FILES: usize = 256;
const CHUNK_PROSE_BYTES: usize = 2 * 1024 * 1024;
// The bound stops the parser workers from running ahead of Vale with every parsed file in memory.
const CHANNEL_BOUND: usize = 64;
// THE IMPLEMENTATION BELOW IS NON-OBVIOUS AND NEEDS A COMMENT EXPLAINING THE RATIONALE.

/// The calling thread parses a group of at most this many files, without workers.
const SERIAL_FILES: usize = 4;

struct Candidate {
    path: String,
    kind: String,
    is_markdown: bool,
    size: u64,
}

/// This enum holds what the check of a file read, which the fix of the same file reuses.
pub(crate) enum Reuse {
    Code { source: Source, view: View },
    Markdown { view: View },
}

/// This struct holds the findings of a check.
/// For each file that needs Vale and has a layout finding, it holds what the check read from the file.
#[derive(Default)]
pub(crate) struct Checked {
    pub(crate) found: Vec<PathFinding>,
    pub(crate) reuse: HashMap<String, Reuse>,
}

/// This struct is a file after Tersely read and classified it, before Vale and the rules run.
struct ParsedFile<'a> {
    path: String,
    /// `filter` selects the rules that apply to the path.
    filter: RuleFilter<'a>,
    prose_bytes: usize,
    body: Body,
}

enum Body {
    Code { source: Source, needs_vale: bool },
    Markdown { lines: Vec<String>, segment: Option<Segment> },
}

fn segment_prose_bytes(segment: &Segment) -> usize {
    segment.pieces.iter().map(|piece| piece.text.len() + 1).sum()
}

fn file_needs_vale(settings: &Config, filter: &RuleFilter<'_>, is_markdown: bool) -> bool {
    needs_vale(|rule| filter.enabled(rule), is_markdown, settings.use_directives)
}

fn prepare_candidates(
    root: &Path,
    mut group: Vec<String>,
    settings: &Config,
    texts: &BTreeMap<String, String>,
) -> Vec<Candidate> {
    group.sort();
    group.dedup();
    let mut candidates: Vec<Candidate> = group
        .into_iter()
        .filter(|path| !matches(path, &settings.exclude))
        .filter_map(|path| {
            let kind = settings.kind(&path).into_owned();
            let is_md = markdown::is_markdown(&kind);
            if !is_md && !readable(&kind) {
                return None;
            }
            let size = if let Some(in_mem) = texts.get(&path) {
                u64::try_from(in_mem.len()).unwrap_or(u64::MAX)
            } else {
                fs::metadata(root.join(&path)).map_or(0, |meta| meta.len())
            };
            Some(Candidate { path, kind, is_markdown: is_md, size })
        })
        .collect();
    // The largest files parse first, so no large file keeps one worker busy after the others finish.
    candidates.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.path.cmp(&b.path)));
    candidates
}

fn parse_in_memory<'a>(
    path: &str,
    kind: &str,
    is_markdown: bool,
    text: &str,
    settings: &'a Config,
) -> Result<Option<ParsedFile<'a>>> {
    ensure_placeable(path, text.len())?;
    let filter = settings.rule_filter(path);
    let needs = file_needs_vale(settings, &filter, is_markdown);
    if is_markdown {
        let lines: Vec<String> = text.lines().map(str::to_string).collect();
        let (segment, prose_bytes) = if needs {
            let seg = markdown::segment_of_file(
                &lines,
                settings.block_patterns(),
                settings.token_patterns(),
                settings.tags(),
            );
            let bytes = segment_prose_bytes(&seg);
            (Some(seg), bytes)
        } else {
            (None, 0)
        };
        return Ok(Some(ParsedFile {
            path: path.to_string(),
            filter,
            prose_bytes,
            body: Body::Markdown { lines, segment },
        }));
    }
    let Some(comments) = comments_of(kind, text) else {
        return Ok(None);
    };
    let source = classify_source(kind, text, settings, comments);
    let prose_bytes = if needs { source.classified.segments.iter().map(segment_prose_bytes).sum() } else { 0 };
    Ok(Some(ParsedFile { path: path.to_string(), filter, prose_bytes, body: Body::Code { source, needs_vale: needs } }))
}

fn parse_candidate<'a>(
    root: &Path,
    cand: &Candidate,
    settings: &'a Config,
    texts: &BTreeMap<String, String>,
) -> Result<Option<ParsedFile<'a>>> {
    if let Some(in_mem) = texts.get(&cand.path) {
        return parse_in_memory(&cand.path, &cand.kind, cand.is_markdown, in_mem, settings);
    }
    let Ok(data) = fs::read(root.join(&cand.path)) else {
        return Ok(None);
    };
    if !cand.is_markdown && data.contains(&0) {
        return Ok(None);
    }
    let text = String::from_utf8_lossy(&data);
    parse_in_memory(&cand.path, &cand.kind, cand.is_markdown, &text, settings)
}

fn file_lines<'f>(file: &'f ParsedFile<'_>) -> &'f [String] {
    match &file.body {
        Body::Code { source, .. } => &source.lines,
        Body::Markdown { lines, .. } => lines,
    }
}

/// Returns the segments of `file` that Vale reads.
fn file_segments<'f>(file: &'f ParsedFile<'_>) -> &'f [Segment] {
    match &file.body {
        Body::Code { source, needs_vale: true } => &source.classified.segments,
        Body::Markdown { segment: Some(segment), .. } => std::slice::from_ref(segment),
        Body::Code { needs_vale: false, .. } | Body::Markdown { segment: None, .. } => &[],
    }
}

/// Checks `file` with the documents of Vale for its segments.
/// With `keep`, a file that needs Vale and has a layout finding also returns what the check read from it.
fn check_one_file(file: ParsedFile<'_>, docs_for_file: Vec<Option<ValeDoc>>, settings: &Config, keep: bool) -> Checked {
    let mut view = View::default();
    let mut file_alerts = Vec::new();
    for (segment, doc) in file_segments(&file).iter().zip(docs_for_file) {
        if let Some(doc) = doc {
            absorb(segment, doc, settings.term_aliases(), file_lines(&file), &mut view, &mut file_alerts);
        }
    }
    view.sort_units();
    let ParsedFile { path, filter, body, .. } = file;
    let (found, reuse) = match body {
        Body::Code { source, needs_vale } => {
            let found = source_findings(&filter, &source, &view, settings, file_alerts);
            (found, (keep && needs_vale).then_some(Reuse::Code { source, view }))
        }
        Body::Markdown { lines, segment } => {
            // The check changes its view of a Markdown file, so the fix gets a copy of the view as Vale read it.
            let pristine = (keep && segment.is_some()).then(|| view.clone());
            let found = markdown_findings(&filter, &lines, &mut view, file_alerts, settings);
            (found, pristine.map(|view| Reuse::Markdown { view }))
        }
    };
    let found: Vec<Finding> = found.into_iter().map(|f| with_severity(f, &settings.severity)).collect();
    let reuse = reuse.filter(|_| found.iter().any(Finding::is_layout));
    let shared: Arc<str> = Arc::from(path.as_str());
    Checked {
        reuse: reuse.map(|reuse| (path, reuse)).into_iter().collect(),
        found: found.into_iter().map(|f| PathFinding::new(Arc::clone(&shared), f)).collect(),
    }
}

fn check_batch(
    vale: &mut ValePool,
    batch: Vec<ParsedFile<'_>>,
    settings: &Config,
    keep: bool,
    out: &mut Checked,
) -> Result<()> {
    // Each segment with prose gets the position of its text in `texts`, and so the position of its document.
    let mut texts = Vec::new();
    let mut slots: Vec<Vec<Option<usize>>> = Vec::with_capacity(batch.len());
    for file in &batch {
        let file_slots = file_segments(file)
            .iter()
            .map(|segment| {
                let text = segment.text();
                (!text.trim().is_empty()).then(|| {
                    texts.push(text);
                    texts.len() - 1
                })
            })
            .collect();
        slots.push(file_slots);
    }

    let text_refs: Vec<&str> = texts.iter().map(String::as_str).collect();
    let mut docs = vale.read_batch(&text_refs, &settings.terms)?.into_iter();
    // The texts of the batch leave memory before `check_one_file` runs on the files in parallel.
    drop(texts);

    // The slots grow with the files and the segments, so the documents arrive in the order of the slots.
    let per_file_docs: Vec<Vec<Option<ValeDoc>>> =
        slots.iter().map(|file_slots| file_slots.iter().map(|slot| slot.and_then(|_| docs.next())).collect()).collect();

    // A single file, such as from `check_text_for_fix`, does not use the thread pool of rayon.
    if batch.len() == 1 {
        if let Some((file, docs_for_file)) = batch.into_iter().zip(per_file_docs).next() {
            let checked = check_one_file(file, docs_for_file, settings, keep);
            out.found.extend(checked.found);
            out.reuse.extend(checked.reuse);
        }
        return Ok(());
    }

    let checked: Vec<_> = batch
        .into_par_iter()
        .zip(per_file_docs.into_par_iter())
        .map(|(file, docs_for_file)| check_one_file(file, docs_for_file, settings, keep))
        .collect();
    for one in checked {
        out.found.extend(one.found);
        out.reuse.extend(one.reuse);
    }
    Ok(())
}

/// Checks one in-memory buffer at `path` under `settings`, reusing `vale`.
pub(crate) fn check_text(path: &str, text: &str, settings: &Config, vale: &mut ValePool) -> Result<Vec<Finding>> {
    Ok(check_text_for_fix(path, text, settings, false, vale)?.0)
}

/// Checks one in-memory buffer as `check_text` does.
/// With `keep`, a buffer that needs Vale and has a layout finding also returns what the check read from it.
pub(crate) fn check_text_for_fix(
    path: &str,
    text: &str,
    settings: &Config,
    keep: bool,
    vale: &mut ValePool,
) -> Result<(Vec<Finding>, Option<Reuse>)> {
    if matches(path, &settings.exclude) {
        return Ok((Vec::new(), None));
    }
    let kind = settings.kind(path);
    let is_md = markdown::is_markdown(&kind);
    if !is_md && !readable(&kind) {
        return Ok((Vec::new(), None));
    }
    let Some(parsed) = parse_in_memory(path, &kind, is_md, text, settings)? else {
        return Ok((Vec::new(), None));
    };
    let mut out = Checked::default();
    check_batch(vale, vec![parsed], settings, keep, &mut out)?;
    out.found.sort();
    Ok((out.found.into_iter().map(|f| f.finding).collect(), out.reuse.into_values().next()))
}

fn run_group(
    root: &Path,
    group: Vec<String>,
    settings: &Config,
    texts: &BTreeMap<String, String>,
    vale: &mut ValePool,
    keep: bool,
    out: &mut Checked,
) -> Result<()> {
    let candidates = prepare_candidates(root, group, settings, texts);
    if candidates.is_empty() {
        return Ok(());
    }
    if candidates.len() <= SERIAL_FILES {
        let mut batch: Vec<ParsedFile<'_>> = Vec::new();
        for cand in &candidates {
            batch.extend(parse_candidate(root, cand, settings, texts)?);
        }
        if !batch.is_empty() {
            check_batch(vale, batch, settings, keep, out)?;
        }
        return Ok(());
    }

    let next_idx = AtomicUsize::new(0);
    let (tx, rx) = mpsc::sync_channel::<Result<ParsedFile<'_>>>(CHANNEL_BOUND);
    let workers = candidates.len().min(std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get));

    std::thread::scope(|scope| {
        for _ in 0..workers {
            let tx_worker = tx.clone();
            let next_ref = &next_idx;
            let cand_ref = &candidates;
            scope.spawn(move || {
                loop {
                    let idx = next_ref.fetch_add(1, Ordering::Relaxed);
                    let Some(cand) = cand_ref.get(idx) else {
                        break;
                    };
                    if let Some(parsed) = parse_candidate(root, cand, settings, texts).transpose()
                        && tx_worker.send(parsed).is_err()
                    {
                        break;
                    }
                }
            });
        }
        drop(tx);

        let mut batch = Vec::with_capacity(CHUNK_FILES.min(candidates.len()));
        let mut batch_bytes = 0usize;
        while let Ok(item) = rx.recv() {
            let item = match item {
                Ok(item) => item,
                Err(err) => {
                    // A worker that blocks on `send` to a full channel ends only when the receiver drops.
                    // The scope joins only after that.
                    drop(rx);
                    return Err(err);
                }
            };
            batch_bytes += item.prose_bytes;
            batch.push(item);
            if batch.len() >= CHUNK_FILES || batch_bytes >= CHUNK_PROSE_BYTES {
                let chunk = std::mem::take(&mut batch);
                batch_bytes = 0;
                if let Err(err) = check_batch(vale, chunk, settings, keep, out) {
                    drop(rx);
                    return Err(err);
                }
            }
        }
        if !batch.is_empty() {
            check_batch(vale, batch, settings, keep, out)?;
        }
        Ok(())
    })
}

/// Runs checks on all `paths` grouped by their configuration source, reusing `vale`.
pub(crate) fn run_with_pool(
    root: &Path,
    paths: &[String],
    resolver: &mut Resolver,
    texts: &BTreeMap<String, String>,
    vale: &mut ValePool,
) -> Result<Vec<PathFinding>> {
    Ok(run_for_fix(root, paths, resolver, texts, vale, false)?.found)
}

/// Runs the checks of `run_with_pool`.
/// With `keep`, the result also holds what the check read from each file that needs Vale and has a layout finding.
pub(crate) fn run_for_fix(
    root: &Path,
    paths: &[String],
    resolver: &mut Resolver,
    texts: &BTreeMap<String, String>,
    vale: &mut ValePool,
    keep: bool,
) -> Result<Checked> {
    let mut group_idx: HashMap<Option<PathBuf>, usize> = HashMap::new();
    let mut groups: Vec<(Option<PathBuf>, Vec<String>)> = Vec::new();
    for key in paths {
        let src = resolver.source(key);
        if let Some(&idx) = group_idx.get(&src) {
            groups[idx].1.push(key.clone());
        } else {
            group_idx.insert(src.clone(), groups.len());
            groups.push((src, vec![key.clone()]));
        }
    }

    let mut out = Checked::default();
    for (source, group) in groups {
        let settings = resolver.load(source.as_deref())?;
        run_group(root, group, &settings, texts, vale, keep, &mut out)?;
    }

    out.found.sort();
    Ok(out)
}

/// This struct holds the text that standard input gave for one path, which Tersely checks in place of the file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Stdin {
    pub(crate) path: String,
    pub(crate) text: String,
}

impl Stdin {
    /// Returns the in-memory texts that the checks read: this one, or none.
    pub(crate) fn buffers(stdin: Option<&Self>) -> BTreeMap<String, String> {
        stdin.map(|input| (input.path.clone(), input.text.clone())).into_iter().collect()
    }
}

/// Runs checks on all `paths` grouped by their configuration source, calling Vale via a bounded streaming pipeline.
pub(crate) fn run(
    root: &Path,
    paths: &[String],
    resolver: &mut Resolver,
    stdin: Option<&Stdin>,
) -> Result<Vec<PathFinding>> {
    let mut vale = ValePool::new();
    run_with_pool(root, paths, resolver, &Stdin::buffers(stdin), &mut vale)
}
