// SPDX-License-Identifier: MIT
//! This file streams candidate files across parser workers, reads their prose and runs the rules.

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
use crate::prose::{self, Rules};
use crate::rules::needs_prose;

use super::file::{Source, classify_source, document_format, markdown_findings, source_findings};

// The chunks bound the files and the prose in memory, and the rules start before the whole group parses.
const CHUNK_FILES: usize = 256;
const CHUNK_PROSE_BYTES: usize = 2 * 1024 * 1024;
// The bound stops the parser workers from running ahead of the rules with every parsed file in memory.
const CHANNEL_BOUND: usize = 64;
// THE IMPLEMENTATION BELOW IS NON-OBVIOUS AND NEEDS A COMMENT EXPLAINING THE RATIONALE.

/// The calling thread parses a group of at most this many files, without workers.
const SERIAL_FILES: usize = 4;

struct Candidate {
    path: String,
    kind: String,
    is_document: bool,
    size: u64,
}

/// This enum holds what the check of a file read, which the fix of the same file reuses.
pub(crate) enum Reuse {
    Code { source: Source, view: View },
    Markdown { view: View },
}

/// This struct holds the findings of a check.
/// For each file that needs prose and has a layout finding, it holds what the check read from the file.
#[derive(Default)]
pub(crate) struct Checked {
    pub(crate) found: Vec<PathFinding>,
    pub(crate) reuse: HashMap<String, Reuse>,
}

/// This struct is a file after Tersely read and classified it, before Tersely reads the prose and runs the rules.
struct ParsedFile<'a> {
    path: String,
    /// `filter` selects the rules that apply to the path.
    filter: RuleFilter<'a>,
    prose_bytes: usize,
    body: Body,
}

enum Body {
    Code {
        source: Source,
        needs_prose: bool,
    },
    /// A Markdown file or a reStructuredText file, which `format` reads.
    Document {
        lines: Vec<String>,
        segment: Option<Segment>,
        format: &'static dyn prose::Format,
    },
}

fn segment_prose_bytes(segment: &Segment) -> usize {
    segment.pieces.iter().map(|piece| piece.text.len() + 1).sum()
}

fn file_needs_prose(settings: &Config, filter: &RuleFilter<'_>, is_document: bool) -> bool {
    needs_prose(|rule| filter.enabled(rule), is_document, settings.use_directives)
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
            let is_doc = markdown::is_document(&kind);
            if !is_doc && !readable(&kind) {
                return None;
            }
            let size = if let Some(in_mem) = texts.get(&path) {
                u64::try_from(in_mem.len()).unwrap_or(u64::MAX)
            } else {
                fs::metadata(root.join(&path)).map_or(0, |meta| meta.len())
            };
            Some(Candidate { path, kind, is_document: is_doc, size })
        })
        .collect();
    // The largest files parse first, so no large file keeps one worker busy after the others finish.
    candidates.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.path.cmp(&b.path)));
    candidates
}

fn parse_in_memory<'a>(path: &str, kind: &str, text: &str, settings: &'a Config) -> Result<Option<ParsedFile<'a>>> {
    ensure_placeable(path, text.len())?;
    let filter = settings.rule_filter(path);
    let format = document_format(kind);
    let needs = file_needs_prose(settings, &filter, format.is_some());
    if let Some(format) = format {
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
            body: Body::Document { lines, segment, format },
        }));
    }
    let Some(comments) = comments_of(kind, text) else {
        return Ok(None);
    };
    let source = classify_source(kind, text, settings, comments);
    let prose_bytes = if needs { source.classified.segments.iter().map(segment_prose_bytes).sum() } else { 0 };
    Ok(Some(ParsedFile {
        path: path.to_string(),
        filter,
        prose_bytes,
        body: Body::Code { source, needs_prose: needs },
    }))
}

fn parse_candidate<'a>(
    root: &Path,
    cand: &Candidate,
    settings: &'a Config,
    texts: &BTreeMap<String, String>,
) -> Result<Option<ParsedFile<'a>>> {
    if let Some(in_mem) = texts.get(&cand.path) {
        return parse_in_memory(&cand.path, &cand.kind, in_mem, settings);
    }
    let Ok(data) = fs::read(root.join(&cand.path)) else {
        return Ok(None);
    };
    if !cand.is_document && data.contains(&0) {
        return Ok(None);
    }
    let text = String::from_utf8_lossy(&data);
    parse_in_memory(&cand.path, &cand.kind, &text, settings)
}

fn file_lines<'f>(file: &'f ParsedFile<'_>) -> &'f [String] {
    match &file.body {
        Body::Code { source, .. } => &source.lines,
        Body::Document { lines, .. } => lines,
    }
}

/// Returns the segments of `file` that the format of the file reads, and that format.
fn file_segments<'f>(file: &'f ParsedFile<'_>) -> (&'f [Segment], &'static dyn prose::Format) {
    match &file.body {
        Body::Code { source, needs_prose: true } => (&source.classified.segments, prose::comment_format()),
        Body::Document { segment: Some(segment), format, .. } => (std::slice::from_ref(segment), *format),
        Body::Code { needs_prose: false, .. } => (&[], prose::comment_format()),
        Body::Document { segment: None, format, .. } => (&[], *format),
    }
}

/// Checks `file`: reads the prose of its segments and runs the rules.
/// With `keep`, a file that needs prose and has a layout finding also returns what the check read from it.
fn check_one_file(file: ParsedFile<'_>, rules: &Rules, settings: &Config, keep: bool) -> Checked {
    let (segments, format) = file_segments(&file);
    let mut view = prose::read_segments(format, segments);
    let file_alerts = prose::findings(&view, file_lines(&file), rules);
    let ParsedFile { path, filter, body, .. } = file;
    let (found, reuse) = match body {
        Body::Code { source, needs_prose } => {
            let found = source_findings(&filter, &source, &view, settings, file_alerts);
            (found, (keep && needs_prose).then_some(Reuse::Code { source, view }))
        }
        Body::Document { lines, segment, .. } => {
            // The check changes its view of a document, so the fix gets a copy of the view as the format read it.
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

fn check_batch(batch: Vec<ParsedFile<'_>>, settings: &Config, keep: bool, out: &mut Checked) -> Result<()> {
    let rules = Rules::new(&settings.terms)?;

    // A single file, such as from `check_text_for_fix`, does not use the thread pool of rayon.
    if batch.len() == 1 {
        for file in batch {
            let checked = check_one_file(file, &rules, settings, keep);
            out.found.extend(checked.found);
            out.reuse.extend(checked.reuse);
        }
        return Ok(());
    }

    let checked: Vec<_> = batch.into_par_iter().map(|file| check_one_file(file, &rules, settings, keep)).collect();
    for one in checked {
        out.found.extend(one.found);
        out.reuse.extend(one.reuse);
    }
    Ok(())
}

/// Checks one in-memory buffer at `path` under `settings`.
pub(crate) fn check_text(path: &str, text: &str, settings: &Config) -> Result<Vec<Finding>> {
    Ok(check_text_for_fix(path, text, settings, false)?.0)
}

/// Checks one in-memory buffer as `check_text` does.
/// With `keep`, a buffer that needs prose and has a layout finding also returns what the check read from it.
pub(crate) fn check_text_for_fix(
    path: &str,
    text: &str,
    settings: &Config,
    keep: bool,
) -> Result<(Vec<Finding>, Option<Reuse>)> {
    if matches(path, &settings.exclude) {
        return Ok((Vec::new(), None));
    }
    let kind = settings.kind(path);
    if !markdown::is_document(&kind) && !readable(&kind) {
        return Ok((Vec::new(), None));
    }
    let Some(parsed) = parse_in_memory(path, &kind, text, settings)? else {
        return Ok((Vec::new(), None));
    };
    let mut out = Checked::default();
    check_batch(vec![parsed], settings, keep, &mut out)?;
    out.found.sort();
    Ok((out.found.into_iter().map(|f| f.finding).collect(), out.reuse.into_values().next()))
}

fn run_group(
    root: &Path,
    group: Vec<String>,
    settings: &Config,
    texts: &BTreeMap<String, String>,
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
            check_batch(batch, settings, keep, out)?;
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
                if let Err(err) = check_batch(chunk, settings, keep, out) {
                    drop(rx);
                    return Err(err);
                }
            }
        }
        if !batch.is_empty() {
            check_batch(batch, settings, keep, out)?;
        }
        Ok(())
    })
}

/// Runs checks on all `paths` grouped by their configuration source, with `texts` in place of the files.
pub(crate) fn run_with_texts(
    root: &Path,
    paths: &[String],
    resolver: &mut Resolver,
    texts: &BTreeMap<String, String>,
) -> Result<Vec<PathFinding>> {
    Ok(run_for_fix(root, paths, resolver, texts, false)?.found)
}

/// Runs the checks of `run_with_texts`.
/// With `keep`, the result also holds what the check read from each file that needs prose and has a layout finding.
pub(crate) fn run_for_fix(
    root: &Path,
    paths: &[String],
    resolver: &mut Resolver,
    texts: &BTreeMap<String, String>,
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
        run_group(root, group, &settings, texts, keep, &mut out)?;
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

/// Runs checks on all `paths` grouped by their configuration source, through a bounded streaming pipeline.
pub(crate) fn run(
    root: &Path,
    paths: &[String],
    resolver: &mut Resolver,
    stdin: Option<&Stdin>,
) -> Result<Vec<PathFinding>> {
    run_with_texts(root, paths, resolver, &Stdin::buffers(stdin))
}
