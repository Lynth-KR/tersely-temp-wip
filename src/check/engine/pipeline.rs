// SPDX-License-Identifier: MIT
//! This file streams candidate files across parser workers, reads their prose and runs the rules.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;

use rayon::prelude::*;

use crate::outcome::diagnostic::{Finding, PathFinding, assign_severity};
use crate::outcome::error::Result;
use crate::parse::{FileKind, Parsed, ensure_placeable, is_binary, parse};
use crate::project::{File, Head, Project};
use crate::prose::{Rules, findings};
use crate::rules::{Rule, Unreadable};
use crate::settings::config::Config;
use crate::text::glob::matches_any_glob;
use crate::text::position::{CharColumn, LineNumber};

use super::file::{document_findings, source_findings};

// The chunks bound the files and the prose in memory, and the rules start before the whole group parses.
const CHUNK_FILES: usize = 256;
const CHUNK_PROSE_BYTES: usize = 2 * 1024 * 1024;
// The bound stops the parser workers from running ahead of the rules with every parsed file in memory.
const CHANNEL_BOUND: usize = 64;
/// The calling thread parses a group of at most this many files, without workers.
/// On 16 cores, the workers require about 1 ms more than the calling thread for 1 to 4 source files of Tersely.
/// From 5 files, the workers require less time, and they require 28% less for 16 files.
const SERIAL_FILES: usize = 4;

struct Candidate {
    path: String,
    kind: FileKind,
    size: u64,
}

/// This struct contains the findings of a check, and the facts about its files that a note reports.
#[derive(Default)]
pub(crate) struct CheckOutcome {
    pub(crate) findings: Vec<PathFinding>,
    /// These are the identifiers of `DocFormatByLanguage::undeclared_languages` for the files that the check read.
    pub(crate) undeclared_languages: BTreeSet<&'static str>,
    /// These are the paths of the Python files whose syntax the grammar of tree-sitter does not accept.
    /// The check read no comment of these files.
    pub(crate) unparsed_paths: BTreeSet<String>,
}

enum CandidateRead {
    /// The parse layer read the file.
    /// The variant boxes the file, because a file is much larger than the finding of the other variant.
    Parsed(Box<ParsedFile>),
    /// Tersely cannot read the file, and the finding of `unreadable` reports it.
    Unreadable(PathFinding),
}

/// This struct is a file after the parse layer read it, before Tersely runs the rules.
struct ParsedFile {
    path: String,
    kind: FileKind,
    prose_bytes: usize,
    lines: Vec<String>,
    parsed: Parsed,
    undeclared_languages: BTreeSet<&'static str>,
}

fn prepare_candidates(
    root: &Path,
    mut group: Vec<File>,
    config: &Config,
    texts: &BTreeMap<String, String>,
) -> Vec<Candidate> {
    group.sort_by(|a, b| a.key.cmp(&b.key));
    group.dedup_by(|a, b| a.key == b.key);
    let mut candidates: Vec<Candidate> = group
        .into_iter()
        .filter(|file| !matches_any_glob(&file.key, &config.exclude))
        .filter_map(|file| {
            let kind = file.kind?;
            let path = file.key;
            let size = if let Some(in_memory_text) = texts.get(&path) {
                u64::try_from(in_memory_text.len()).unwrap_or(u64::MAX)
            } else {
                fs::metadata(root.join(&path)).map_or(0, |metadata| metadata.len())
            };
            Some(Candidate { path, kind, size })
        })
        .collect();
    // The largest files parse first, so no large file occupies one worker after the others finish.
    candidates.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.path.cmp(&b.path)));
    candidates
}

fn parse_in_memory(path: &str, kind: FileKind, text: &str, config: &Config) -> Result<Option<ParsedFile>> {
    ensure_placeable(path, text.len())?;
    let Some(parsed) = parse(path, kind, text, &config.parse_settings()) else {
        return Ok(None);
    };
    let prose_bytes = parsed.prose.units.iter().map(|unit| unit.text.len() + 1).sum();
    let lines = text.lines().map(str::to_string).collect();
    let undeclared_languages = config.doc_formats.undeclared_languages(kind, text);
    Ok(Some(ParsedFile { path: path.to_string(), kind, prose_bytes, lines, parsed, undeclared_languages }))
}

fn parse_candidate(
    root: &Path,
    candidate: &Candidate,
    config: &Config,
    texts: &BTreeMap<String, String>,
) -> Result<Option<CandidateRead>> {
    if let Some(in_memory_text) = texts.get(&candidate.path) {
        return Ok(parse_in_memory(&candidate.path, candidate.kind, in_memory_text, config)?
            .map(|file| CandidateRead::Parsed(Box::new(file))));
    }
    // A file that the check cannot read is a finding and not an error, so the check still reads the other files.
    // No rule read the file, so if the check skips it silently, the file passes as clean.
    let data = match fs::read(root.join(&candidate.path)) {
        Ok(data) => data,
        Err(err) => {
            let message = format!(
                "Tersely cannot read the file ({err}), so no rule checked it: make it readable, or add it to `exclude`"
            );
            // `severity` cannot name `unreadable`, so the finding has its default severity.
            let finding = Unreadable.finding(LineNumber::FIRST, CharColumn::FIRST, message);
            return Ok(Some(CandidateRead::Unreadable(PathFinding::new(Arc::from(candidate.path.as_str()), finding))));
        }
    };
    if is_binary(&data) {
        return Ok(None);
    }
    let text = String::from_utf8_lossy(&data);
    Ok(parse_in_memory(&candidate.path, candidate.kind, &text, config)?
        .map(|file| CandidateRead::Parsed(Box::new(file))))
}

/// Checks `file` by running the rules on what the parse layer read.
fn check_one_file(file: ParsedFile, rules: &Rules, config: &Config) -> CheckOutcome {
    let ParsedFile { path, kind, lines, parsed, undeclared_languages, .. } = file;
    let has_unparsed_syntax = parsed.has_unparsed_syntax;
    let prose_findings = findings(&parsed.prose, &lines, rules);
    let file_findings = if kind.is_document() {
        document_findings(&lines, &parsed, prose_findings, config)
    } else {
        source_findings(&parsed, &lines, kind.language(), config, prose_findings)
    };
    let severities = config.severities(&path);
    let shared_path: Arc<str> = Arc::from(path.as_str());
    CheckOutcome {
        unparsed_paths: has_unparsed_syntax.then(|| path.clone()).into_iter().collect(),
        findings: file_findings
            .into_iter()
            .map(|finding| PathFinding::new(Arc::clone(&shared_path), assign_severity(finding, &severities)))
            .collect(),
        undeclared_languages,
    }
}

fn check_batch(batch: Vec<ParsedFile>, config: &Config, outcome: &mut CheckOutcome) -> Result<()> {
    let rules = Rules::new(&config.terms)?;

    // A single file, such as one from `check_text`, has no work to split.
    // The thread pool of `rayon` adds only the cost of dispatching the file to a worker.
    if batch.len() == 1 {
        for file in batch {
            let file_outcome = check_one_file(file, &rules, config);
            outcome.findings.extend(file_outcome.findings);
            outcome.undeclared_languages.extend(file_outcome.undeclared_languages);
            outcome.unparsed_paths.extend(file_outcome.unparsed_paths);
        }
        return Ok(());
    }

    let file_outcomes: Vec<_> = batch.into_par_iter().map(|file| check_one_file(file, &rules, config)).collect();
    for file_outcome in file_outcomes {
        outcome.findings.extend(file_outcome.findings);
        outcome.undeclared_languages.extend(file_outcome.undeclared_languages);
        outcome.unparsed_paths.extend(file_outcome.unparsed_paths);
    }
    Ok(())
}

pub(crate) fn check_text(file: &File, text: &str) -> Result<Vec<Finding>> {
    let (path, config) = (file.key.as_str(), &*file.config);
    if matches_any_glob(path, &config.exclude) {
        return Ok(Vec::new());
    }
    let Some(kind) = file.kind else {
        return Ok(Vec::new());
    };
    let Some(parsed) = parse_in_memory(path, kind, text, config)? else {
        return Ok(Vec::new());
    };
    let mut outcome = CheckOutcome::default();
    check_batch(vec![parsed], config, &mut outcome)?;
    outcome.findings.sort();
    Ok(outcome.findings.into_iter().map(|item| item.finding).collect())
}

fn run_group(
    root: &Path,
    group: Vec<File>,
    config: &Config,
    texts: &BTreeMap<String, String>,
    outcome: &mut CheckOutcome,
) -> Result<()> {
    let candidates = prepare_candidates(root, group, config, texts);
    if candidates.is_empty() {
        return Ok(());
    }
    if candidates.len() <= SERIAL_FILES {
        let mut batch: Vec<ParsedFile> = Vec::new();
        for candidate in &candidates {
            match parse_candidate(root, candidate, config, texts)? {
                Some(CandidateRead::Parsed(file)) => batch.push(*file),
                Some(CandidateRead::Unreadable(finding)) => outcome.findings.push(finding),
                None => {}
            }
        }
        if !batch.is_empty() {
            check_batch(batch, config, outcome)?;
        }
        return Ok(());
    }

    let next_index = AtomicUsize::new(0);
    let (sender, receiver) = mpsc::sync_channel::<Result<CandidateRead>>(CHANNEL_BOUND);
    let workers = candidates.len().min(std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get));

    std::thread::scope(|scope| {
        for _ in 0..workers {
            let worker_sender = sender.clone();
            let next_ref = &next_index;
            let candidates_ref = &candidates;
            scope.spawn(move || {
                loop {
                    let index = next_ref.fetch_add(1, Ordering::Relaxed);
                    let Some(candidate) = candidates_ref.get(index) else {
                        break;
                    };
                    if let Some(read_result) = parse_candidate(root, candidate, config, texts).transpose()
                        && worker_sender.send(read_result).is_err()
                    {
                        break;
                    }
                }
            });
        }
        drop(sender);

        let mut batch = Vec::with_capacity(CHUNK_FILES.min(candidates.len()));
        let mut batch_bytes = 0usize;
        while let Ok(read_result) = receiver.recv() {
            let parsed_file = match read_result {
                Ok(CandidateRead::Parsed(file)) => *file,
                Ok(CandidateRead::Unreadable(finding)) => {
                    outcome.findings.push(finding);
                    continue;
                }
                Err(err) => {
                    // A worker that blocks on `send` to a full channel ends only when the receiver drops.
                    // The scope joins only after that.
                    drop(receiver);
                    return Err(err);
                }
            };
            batch_bytes += parsed_file.prose_bytes;
            batch.push(parsed_file);
            if batch.len() >= CHUNK_FILES || batch_bytes >= CHUNK_PROSE_BYTES {
                let chunk = std::mem::take(&mut batch);
                batch_bytes = 0;
                if let Err(err) = check_batch(chunk, config, outcome) {
                    drop(receiver);
                    return Err(err);
                }
            }
        }
        if !batch.is_empty() {
            check_batch(batch, config, outcome)?;
        }
        Ok(())
    })
}

/// Runs checks on all `paths` grouped by their configuration source, with `texts` in place of disk files.
pub(crate) fn run_with_texts(
    root: &Path,
    paths: &[String],
    project: &mut Project,
    texts: &BTreeMap<String, String>,
) -> Result<CheckOutcome> {
    let mut group_index_by_source: HashMap<Option<PathBuf>, usize> = HashMap::new();
    let mut groups: Vec<(Option<PathBuf>, Vec<File>)> = Vec::new();
    for key in paths {
        let config_source = project.source(key);
        let head = match texts.get(key) {
            Some(text) => Head::Text(text),
            None => Head::Disk(&root.join(key)),
        };
        let file = project.file(key, head)?;
        if let Some(&index) = group_index_by_source.get(&config_source) {
            groups[index].1.push(file);
        } else {
            group_index_by_source.insert(config_source.clone(), groups.len());
            groups.push((config_source, vec![file]));
        }
    }

    let mut outcome = CheckOutcome::default();
    for (config_source, group) in groups {
        let config = project.load(config_source.as_deref())?;
        run_group(root, group, &config, texts, &mut outcome)?;
    }

    outcome.findings.sort();
    Ok(outcome)
}

/// This struct stores the text that standard input provided for one path, which Tersely checks in place of the file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Stdin {
    pub(crate) path: String,
    pub(crate) text: String,
}

impl Stdin {
    /// Returns the in-memory texts that the checks read.
    /// They are the text of `stdin` if it contains one, and no text otherwise.
    pub(crate) fn buffers(stdin: Option<&Self>) -> BTreeMap<String, String> {
        stdin.map(|input| (input.path.clone(), input.text.clone())).into_iter().collect()
    }
}

/// Runs checks on all `paths` grouped by their configuration source, through a bounded streaming pipeline.
pub(crate) fn run(root: &Path, paths: &[String], project: &mut Project, stdin: Option<&Stdin>) -> Result<CheckOutcome> {
    run_with_texts(root, paths, project, &Stdin::buffers(stdin))
}
