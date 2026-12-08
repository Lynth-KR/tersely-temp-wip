// SPDX-License-Identifier: MIT
//! Streams candidate files across parser workers and runs batched Vale and rule execution.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;

use rayon::prelude::*;

use crate::comments::extract::{comments_of, readable};
use crate::config::{Config, Resolver};
use crate::diagnostic::{Finding, source_order, with_severity};
use crate::document::{Segment, View, view_of};
use crate::error::Result;
use crate::markdown;
use crate::paths::matches;
use crate::rules::needs_vale;
use crate::vale::{ValeDoc, ValePool, alert_findings};

use super::file::{Source, classify_source, markdown_findings, source_findings};

const CHUNK_FILES: usize = 256;
const CHUNK_PROSE_BYTES: usize = 2 * 1024 * 1024;
const CHANNEL_BOUND: usize = 64;

struct Candidate {
    path: String,
    kind: String,
    is_markdown: bool,
    size: u64,
}

enum ParsedFile {
    Code { path: String, kind: String, source: Source, needs_vale: bool, prose_bytes: usize },
    Markdown { path: String, kind: String, lines: Vec<String>, segment: Option<Segment>, prose_bytes: usize },
}

impl ParsedFile {
    fn prose_bytes(&self) -> usize {
        match self {
            Self::Code { prose_bytes, .. } | Self::Markdown { prose_bytes, .. } => *prose_bytes,
        }
    }
}

fn segment_prose_bytes(segment: &Segment) -> usize {
    segment.pieces.iter().map(|piece| piece.text.len() + 1).sum()
}

fn file_needs_vale(settings: &Config, path: &str, is_markdown: bool) -> bool {
    needs_vale(|rule| settings.rule_enabled(path, rule), is_markdown, settings.use_directives)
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
            let kind = settings.kind(&path);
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
    candidates.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.path.cmp(&b.path)));
    candidates
}

fn parse_in_memory(path: &str, kind: &str, is_markdown: bool, text: &str, settings: &Config) -> Option<ParsedFile> {
    if is_markdown {
        let lines = markdown::lines_of_text(text);
        let (segment, prose_bytes) = if file_needs_vale(settings, path, true) {
            let seg =
                markdown::segment_of_file(&lines, &settings.block_ignores, &settings.token_ignores, &settings.tags());
            let bytes = segment_prose_bytes(&seg);
            (Some(seg), bytes)
        } else {
            (None, 0)
        };
        return Some(ParsedFile::Markdown {
            path: path.to_string(),
            kind: kind.to_string(),
            lines,
            segment,
            prose_bytes,
        });
    }
    let comments = comments_of(kind, text)?;
    let source = classify_source(kind, text, settings, comments);
    let needs = file_needs_vale(settings, path, false);
    let prose_bytes = if needs { source.classified.segments.iter().map(segment_prose_bytes).sum() } else { 0 };
    Some(ParsedFile::Code { path: path.to_string(), kind: kind.to_string(), source, needs_vale: needs, prose_bytes })
}

fn parse_candidate(
    root: &Path,
    cand: &Candidate,
    settings: &Config,
    texts: &BTreeMap<String, String>,
) -> Option<ParsedFile> {
    if let Some(in_mem) = texts.get(&cand.path) {
        return parse_in_memory(&cand.path, &cand.kind, cand.is_markdown, in_mem, settings);
    }
    let full = root.join(&cand.path);
    if !full.is_file() {
        return None;
    }
    let data = fs::read(&full).ok()?;
    if !cand.is_markdown && data.contains(&0) {
        return None;
    }
    let text = String::from_utf8_lossy(&data);
    parse_in_memory(&cand.path, &cand.kind, cand.is_markdown, &text, settings)
}

fn check_one_file(file: ParsedFile, docs_for_file: Vec<Option<ValeDoc>>, settings: &Config) -> Vec<(String, Finding)> {
    let mut view = View::default();
    let mut file_alerts = Vec::new();
    match file {
        ParsedFile::Code { path, kind, source, needs_vale: needs, .. } => {
            if needs {
                for (seg, doc_opt) in source.classified.segments.iter().zip(docs_for_file) {
                    if let Some(doc) = doc_opt {
                        view_of(seg, &doc.prose, &mut view);
                        file_alerts.extend(alert_findings(seg, &doc, &settings.terms));
                    }
                }
                view.sort_units();
            }
            source_findings(&path, &kind, &source, &view, settings, &file_alerts)
                .into_iter()
                .map(|f| (path.clone(), with_severity(f, &settings.severity)))
                .collect()
        }
        ParsedFile::Markdown { path, kind, lines, segment, .. } => {
            if let Some(seg) = segment
                && let Some(Some(doc)) = docs_for_file.into_iter().next()
            {
                view_of(&seg, &doc.prose, &mut view);
                file_alerts.extend(alert_findings(&seg, &doc, &settings.terms));
                view.sort_units();
            }
            markdown_findings(&path, &kind, &lines, &mut view, &file_alerts, settings)
                .into_iter()
                .map(|f| (path.clone(), with_severity(f, &settings.severity)))
                .collect()
        }
    }
}

fn check_batch(
    vale: &mut ValePool,
    batch: Vec<ParsedFile>,
    settings: &Config,
    out: &mut Vec<(String, Finding)>,
) -> Result<()> {
    let mut texts = Vec::new();
    let mut flags: Vec<Vec<bool>> = Vec::with_capacity(batch.len());
    for file in &batch {
        let mut file_flags = Vec::new();
        match file {
            ParsedFile::Code { source, needs_vale: true, .. } => {
                for seg in &source.classified.segments {
                    let text = seg.text();
                    let keep = !text.trim().is_empty();
                    file_flags.push(keep);
                    if keep {
                        texts.push(text);
                    }
                }
            }
            ParsedFile::Markdown { segment: Some(seg), .. } => {
                let text = seg.text();
                let keep = !text.trim().is_empty();
                file_flags.push(keep);
                if keep {
                    texts.push(text);
                }
            }
            ParsedFile::Code { needs_vale: false, .. } | ParsedFile::Markdown { segment: None, .. } => {}
        }
        flags.push(file_flags);
    }

    let docs = if texts.is_empty() {
        Vec::new()
    } else {
        let text_refs: Vec<&str> = texts.iter().map(String::as_str).collect();
        vale.read_batch(&text_refs, &settings.terms)?
    };
    drop(texts);

    let mut doc_iter = docs.into_iter();
    let mut per_file_docs: Vec<Vec<Option<ValeDoc>>> = Vec::with_capacity(batch.len());
    for file_flags in flags {
        let mut file_docs = Vec::with_capacity(file_flags.len());
        for used in file_flags {
            file_docs.push(if used { doc_iter.next() } else { None });
        }
        per_file_docs.push(file_docs);
    }

    if batch.len() == 1 {
        if let Some((file, docs_for_file)) = batch.into_iter().zip(per_file_docs).next() {
            out.extend(check_one_file(file, docs_for_file, settings));
        }
        return Ok(());
    }

    let batch_found: Vec<(String, Finding)> = batch
        .into_par_iter()
        .zip(per_file_docs.into_par_iter())
        .flat_map_iter(|(file, docs_for_file)| check_one_file(file, docs_for_file, settings))
        .collect();
    out.extend(batch_found);
    Ok(())
}

/// Checks one in-memory buffer at `path` under `settings`, reusing `vale`.
pub(crate) fn check_text(path: &str, text: &str, settings: &Config, vale: &mut ValePool) -> Result<Vec<Finding>> {
    if matches(path, &settings.exclude) {
        return Ok(Vec::new());
    }
    let kind = settings.kind(path);
    let is_md = markdown::is_markdown(&kind);
    if !is_md && !readable(&kind) {
        return Ok(Vec::new());
    }
    let Some(parsed) = parse_in_memory(path, &kind, is_md, text, settings) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    check_batch(vale, vec![parsed], settings, &mut out)?;
    out.sort_by(source_order);
    Ok(out.into_iter().map(|(_, finding)| finding).collect())
}

fn run_group(
    root: &Path,
    group: Vec<String>,
    settings: &Config,
    texts: &BTreeMap<String, String>,
    vale: &mut ValePool,
    found: &mut Vec<(String, Finding)>,
) -> Result<()> {
    let candidates = prepare_candidates(root, group, settings, texts);
    if candidates.is_empty() {
        return Ok(());
    }
    if candidates.len() == 1
        && let Some(in_mem) = texts.get(&candidates[0].path)
    {
        let path = &candidates[0].path;
        let single = check_text(path, in_mem, settings, vale)?;
        found.extend(single.into_iter().map(|finding| (path.clone(), finding)));
        return Ok(());
    }
    if candidates.len() <= 4 {
        let batch: Vec<ParsedFile> =
            candidates.iter().filter_map(|cand| parse_candidate(root, cand, settings, texts)).collect();
        if !batch.is_empty() {
            check_batch(vale, batch, settings, found)?;
        }
        return Ok(());
    }

    let next_idx = AtomicUsize::new(0);
    let (tx, rx) = mpsc::sync_channel::<ParsedFile>(CHANNEL_BOUND);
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
                    if let Some(parsed) = parse_candidate(root, cand, settings, texts)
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
            batch_bytes += item.prose_bytes();
            batch.push(item);
            if batch.len() >= CHUNK_FILES || batch_bytes >= CHUNK_PROSE_BYTES {
                let chunk = std::mem::take(&mut batch);
                batch_bytes = 0;
                if let Err(err) = check_batch(vale, chunk, settings, found) {
                    drop(rx);
                    return Err(err);
                }
            }
        }
        if !batch.is_empty() {
            check_batch(vale, batch, settings, found)?;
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
) -> Result<Vec<(String, Finding)>> {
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

    let mut found: Vec<(String, Finding)> = Vec::new();
    for (source, group) in groups {
        let settings = resolver.load(source.as_deref())?;
        run_group(root, group, &settings, texts, vale, &mut found)?;
    }

    found.sort_by(source_order);
    Ok(found)
}

/// Runs checks on all `paths` grouped by their configuration source, calling Vale via a bounded streaming pipeline.
pub(crate) fn run(
    root: &Path,
    paths: &[String],
    resolver: &mut Resolver,
    texts: &BTreeMap<String, String>,
) -> Result<Vec<(String, Finding)>> {
    let mut vale = ValePool::new();
    run_with_pool(root, paths, resolver, texts, &mut vale)
}
