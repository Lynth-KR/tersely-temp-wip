// SPDX-License-Identifier: MIT
//! Bridges document segments to the statically linked Go `tersely-vale` engine.

mod ffi;
mod protocol;
mod styles;
mod view;

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::path::{Path, PathBuf};

use crate::assets::{TERMS, vale_alias};
use crate::diagnostic::Finding;
use crate::document::{Segment, View};
use crate::error::{Error, Result};
use crate::text::{byte_of_char, char_column};

use ffi::{RawSession, read_once, structure_once};
use protocol::{RawValeAlert, encode_inputs, parse_vale_docs};
use styles::stage_vale_config;
use view::view_of;

pub(crate) use protocol::ValeDoc;
pub(crate) use styles::prepare_vale_styles;

/// Reusable Go Vale linter session for multiple document batches under one configuration.
pub(crate) struct ValeSession {
    raw: RawSession,
    _tmp: tempfile::TempDir,
}

impl ValeSession {
    /// Initializes a Go Vale session with `styles` and project `terms`.
    pub(crate) fn open(styles: &Path, terms: &BTreeMap<String, Vec<String>>) -> Result<Self> {
        let (tmp, ini_path) = stage_vale_config(styles, terms)?;
        let ini_str = ini_path.to_string_lossy();
        let raw = RawSession::open(ini_str.as_bytes())?;
        Ok(Self { raw, _tmp: tmp })
    }

    /// Parses one batch of Markdown documents using the open Go Vale session.
    pub(crate) fn read_batch(&self, texts: &[&str]) -> Result<Vec<ValeDoc>> {
        if texts.is_empty() {
            return Ok(Vec::new());
        }
        let docs_json = encode_inputs(texts)?;
        let out_buf = self.raw.batch(&docs_json)?;
        drop(docs_json);
        parse_vale_docs(out_buf.as_slice(), texts.len())
    }

    /// Parses all non-empty `segments` using this open session and returns their combined `View`.
    pub(crate) fn read_view(&self, segments: &[Segment]) -> Result<View> {
        let mut order: Vec<(&Segment, String)> = Vec::new();
        for segment in segments {
            let text = segment.text();
            if !text.trim().is_empty() {
                order.push((segment, text));
            }
        }
        let mut view = View::default();
        if order.is_empty() {
            return Ok(view);
        }
        let text_refs: Vec<&str> = order.iter().map(|(_, text)| text.as_str()).collect();
        let docs = self.read_batch(&text_refs)?;
        for ((segment, _), doc) in order.iter().zip(docs) {
            view_of(segment, doc, &mut view);
        }
        view.sort_units();
        Ok(view)
    }
}

/// Reusable pool of Go `ValeSession` handles keyed by `[terms]` configuration.
#[derive(Default)]
pub(crate) struct ValePool {
    styles: Option<PathBuf>,
    sessions: BTreeMap<BTreeMap<String, Vec<String>>, ValeSession>,
    /// The number of calls to Vale, which the tests read.
    #[cfg(test)]
    pub(crate) calls: usize,
}

impl ValePool {
    /// Creates an empty pool that lazily stages styles and opens `ValeSession` handles on demand.
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Drops cached sessions when configuration changes while keeping staged styles.
    pub(crate) fn clear(&mut self) {
        self.sessions.clear();
    }

    fn session(&mut self, terms: &BTreeMap<String, Vec<String>>) -> Result<&ValeSession> {
        let styles = if let Some(path) = &self.styles {
            path.clone()
        } else {
            let prepared = prepare_vale_styles()?;
            self.styles = Some(prepared.clone());
            prepared
        };
        match self.sessions.entry(terms.clone()) {
            Entry::Occupied(entry) => Ok(entry.into_mut()),
            Entry::Vacant(entry) => Ok(entry.insert(ValeSession::open(&styles, terms)?)),
        }
    }

    /// Parses `texts` under `terms`, skipping Vale initialization when `texts` is empty.
    pub(crate) fn read_batch(&mut self, texts: &[&str], terms: &BTreeMap<String, Vec<String>>) -> Result<Vec<ValeDoc>> {
        if texts.is_empty() {
            return Ok(Vec::new());
        }
        #[cfg(test)]
        {
            self.calls += 1;
        }
        self.session(terms)?.read_batch(texts)
    }

    /// Parses non-empty `segments` under `terms`, returning an empty `View` when no segment has prose.
    pub(crate) fn read_view(&mut self, segments: &[Segment], terms: &BTreeMap<String, Vec<String>>) -> Result<View> {
        if !segments.iter().any(|segment| segment.pieces.iter().any(|piece| !piece.text.trim().is_empty())) {
            return Ok(View::default());
        }
        #[cfg(test)]
        {
            self.calls += 1;
        }
        self.session(terms)?.read_view(segments)
    }
}

/// Calls the Go `c-archive` batch entrypoint on `texts` and returns one `ValeDoc` per input.
pub(crate) fn run_vale(styles: &Path, texts: &[&str], terms: &BTreeMap<String, Vec<String>>) -> Result<Vec<ValeDoc>> {
    if texts.is_empty() {
        return Ok(Vec::new());
    }
    let (_tmp, ini_path) = stage_vale_config(styles, terms)?;
    let docs_json = encode_inputs(texts)?;
    let ini_str = ini_path.to_string_lossy();
    let out_buf = read_once(ini_str.as_bytes(), &docs_json)?;
    drop(docs_json);
    parse_vale_docs(out_buf.as_slice(), texts.len())
}

/// Runs Vale structure analysis via FFI (`tersely_vale_structure`), used by `--same-structure` and tests.
pub(crate) fn run_vale_structure(texts: &[&str]) -> Result<serde_json::Value> {
    let docs_json = encode_inputs(texts)?;
    let out_buf = structure_once(&docs_json)?;
    serde_json::from_slice(out_buf.as_slice())
        .map_err(|err| Error::vale(format!("failed to parse structure JSON: {err}")))
}

fn replacement_of(matched: &str, terms: &BTreeMap<String, Vec<String>>) -> Option<String> {
    let target = matched.to_lowercase();
    for (term, others) in terms {
        if others.iter().any(|o| o.to_lowercase() == target) {
            let first_upper = matched.chars().next().is_some_and(char::is_uppercase);
            if first_upper {
                let mut chars = term.chars();
                if let Some(first) = chars.next() {
                    let mut out: String = first.to_uppercase().collect();
                    out.push_str(chars.as_str());
                    return Some(out);
                }
            }
            return Some(term.clone());
        }
    }
    None
}

fn name_in_source(text: &str, index: usize, matched: &str) -> (usize, String) {
    let bytes = text.as_bytes();
    let mut start = index;
    let mut end = index + matched.len();
    while start > 0 && end < bytes.len() && bytes[start - 1] == b'_' && bytes[end] == b'_' {
        start -= 1;
        end += 1;
    }
    let slice = if end <= bytes.len() { text[start..end].to_string() } else { matched.to_string() };
    (start, slice)
}

/// Adds the prose of `doc` to `view` and the alerts of `doc` to `alerts`, for `segment`.
pub(crate) fn absorb(
    segment: &Segment,
    mut doc: ValeDoc,
    terms: &BTreeMap<String, Vec<String>>,
    lines: &[String],
    view: &mut View,
    alerts: &mut Vec<Finding>,
) {
    let read = std::mem::take(&mut doc.alerts);
    view_of(segment, doc, view);
    alerts.extend(alert_findings(segment, &read, terms, lines));
}

fn alert_findings(
    segment: &Segment,
    read: &[RawValeAlert],
    terms: &BTreeMap<String, Vec<String>>,
    lines: &[String],
) -> Vec<Finding> {
    let mut found = Vec::new();
    for alert in read {
        let Some(raw_rule) = alert.check.strip_prefix("Tersely.") else {
            continue;
        };
        let rule = vale_alias(raw_rule).unwrap_or(raw_rule);
        if alert.line == 0 || alert.line > segment.pieces.len() {
            continue;
        }
        let piece = &segment.pieces[alert.line - 1];
        // Vale counts the columns of an alert in runes.
        // Everything after this line counts bytes.
        let mut index = byte_of_char(&piece.text, alert.span[0].saturating_sub(1));
        let mut matched = alert.matched.clone();
        let mut message = alert.message.clone();
        if rule == "CodeName" {
            let (new_idx, name) = name_in_source(&piece.text, index, &matched);
            index = new_idx;
            if !matched.is_empty() {
                let from = format!("'{matched}'");
                let to = format!("'{name}'");
                if let Some(pos) = message.find(&from) {
                    message.replace_range(pos..pos + from.len(), &to);
                }
            }
            matched = name;
        }
        let col = piece
            .columns
            .get(index..)
            .and_then(|slice| slice.iter().flatten().next().copied())
            .or_else(|| piece.columns.iter().rev().flatten().next().copied())
            .unwrap_or(0);
        let replacement = if rule == TERMS { replacement_of(&matched, terms) } else { None };
        // The column of a finding counts characters, and the place of a byte counts bytes of the source line.
        let column = lines.get(piece.line.wrapping_sub(1)).map_or(col + 1, |line| char_column(line, col));
        let mut finding = Finding::new(piece.line, rule, message, alert.severity, column);
        finding.length = matched.chars().count();
        finding.replacement = replacement;
        found.push(finding);
    }
    found
}

pub(crate) type ProseResult = (BTreeMap<String, View>, BTreeMap<String, Vec<Finding>>);

/// Parses all non-empty segments in one Vale batch and returns file views and Vale alerts.
/// `lines` holds the source lines of each file, which turn the byte places of an alert into columns.
pub(crate) fn read_prose(
    styles: &Path,
    segments: &BTreeMap<String, Vec<Segment>>,
    lines: &BTreeMap<String, &[String]>,
    terms: &BTreeMap<String, Vec<String>>,
) -> Result<ProseResult> {
    let mut order: Vec<(&str, &Segment, String)> = Vec::new();
    for (path, items) in segments {
        for segment in items {
            let text = segment.text();
            if !text.trim().is_empty() {
                order.push((path.as_str(), segment, text));
            }
        }
    }
    let text_refs: Vec<&str> = order.iter().map(|(_, _, t)| t.as_str()).collect();
    let docs = run_vale(styles, &text_refs, terms)?;

    let mut views: BTreeMap<String, View> = segments.keys().map(|p| (p.clone(), View::default())).collect();
    let mut alerts: BTreeMap<String, Vec<Finding>> = segments.keys().map(|p| (p.clone(), Vec::new())).collect();

    for ((path, segment, _), doc) in order.iter().zip(docs) {
        if let Some(view) = views.get_mut(*path)
            && let Some(list) = alerts.get_mut(*path)
        {
            absorb(segment, doc, terms, lines.get(*path).copied().unwrap_or_default(), view, list);
        }
    }
    for view in views.values_mut() {
        view.sort_units();
    }
    Ok((views, alerts))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diagnostic::Severity;
    use crate::document::{Piece, Tag, markdown_segment, places_of};
    use std::error::Error as StdError;

    #[test]
    fn vale_c_archive_handles_empty_and_non_empty_batches() -> std::result::Result<(), Box<dyn StdError>> {
        let styles = prepare_vale_styles()?;
        let empty = run_vale(&styles, &[], &BTreeMap::new())?;
        assert!(empty.is_empty());

        let docs = run_vale(&styles, &["Note that the parser should handle it."], &BTreeMap::new())?;
        assert_eq!(docs.len(), 1);
        assert_eq!(docs[0].blocks.len(), 1);
        assert!(docs[0].alerts.iter().any(|a| a.check == "Tersely.Ceremony"));
        Ok(())
    }

    #[test]
    fn vale_c_archive_handles_terms_and_unicode_columns() -> std::result::Result<(), Box<dyn StdError>> {
        let styles = prepare_vale_styles()?;
        let mut terms = BTreeMap::new();
        terms.insert("check".to_string(), vec!["audit".to_string()]);
        let lines = vec!["Alpha &emsp; audit.".to_string()];
        let seg = markdown_segment(&lines);
        let mut segs = BTreeMap::new();
        segs.insert("a.md".to_string(), vec![seg]);
        let sources = BTreeMap::from([("a.md".to_string(), lines.as_slice())]);
        let (views, alerts) = read_prose(&styles, &segs, &sources, &terms)?;
        assert_eq!(views["a.md"].units[0].text, "Alpha \u{2003} audit.");
        let finding = alerts["a.md"].iter().find(|f| f.rule == "Terms").ok_or("missing Terms finding")?;
        assert_eq!(finding.column, 14);
        assert_eq!(finding.replacement.as_deref(), Some("check"));
        Ok(())
    }

    #[test]
    fn vale_c_archive_reports_invalid_config_error() -> std::result::Result<(), Box<dyn StdError>> {
        let tmp = tempfile::tempdir()?;
        let Err(err) = run_vale(tmp.path(), &["Hello."], &BTreeMap::new()) else {
            return Err("expected invalid config error".into());
        };
        assert!(matches!(&err, Error::Vale(msg) if msg.contains("tersely-vale failed")), "{err}");
        Ok(())
    }

    #[test]
    fn name_in_source_recovers_surrounding_underscores() {
        let line = "Use __VA_ARGS__ here.";
        let seg = Segment {
            pieces: vec![Piece { line: 1, text: line.to_string(), columns: places_of(line, 0) }],
            tag: Tag::None,
        };
        let doc = ValeDoc {
            alerts: vec![RawValeAlert {
                check: "Tersely.CodeName".to_string(),
                severity: Severity::Suggestion,
                line: 1,
                span: [7, 13],
                matched: "VA_ARGS".to_string(),
                message: "Put 'VA_ARGS' in backticks.".to_string(),
            }],
            ..ValeDoc::default()
        };
        let found = alert_findings(&seg, &doc.alerts, &BTreeMap::new(), &[line.to_string()]);
        assert_eq!(found[0].column, 5);
        assert_eq!(found[0].length, 11);
        assert_eq!(found[0].message, "Put '__VA_ARGS__' in backticks.");
    }

    #[test]
    fn an_alert_after_non_ascii_text_reports_the_character_column_of_its_match() {
        let line = "\u{e9}\u{20ac}\u{1f600} audit.";
        let seg = Segment {
            pieces: vec![Piece { line: 1, text: line.to_string(), columns: places_of(line, 0) }],
            tag: Tag::None,
        };
        let doc = ValeDoc {
            alerts: vec![RawValeAlert {
                check: "Tersely.Ceremony".to_string(),
                severity: Severity::Suggestion,
                line: 1,
                span: [5, 10],
                matched: "audit".to_string(),
                message: "m".to_string(),
            }],
            ..ValeDoc::default()
        };
        let found = alert_findings(&seg, &doc.alerts, &BTreeMap::new(), &[line.to_string()]);
        assert_eq!((found[0].line, found[0].column, found[0].length), (1, 5, 5));
    }

    #[test]
    fn vale_session_matches_single_batch() -> std::result::Result<(), Box<dyn StdError>> {
        let styles = prepare_vale_styles()?;
        let texts = ["Note that the parser should handle it.", "Second sentence works."];
        let want = run_vale(&styles, &texts, &BTreeMap::new())?;

        let session = ValeSession::open(&styles, &BTreeMap::new())?;
        let mut first = session.read_batch(&texts[..1])?;
        let second = session.read_batch(&texts[1..])?;
        first.extend(second);

        assert_eq!(first.len(), want.len());
        for (got_doc, want_doc) in first.iter().zip(want.iter()) {
            assert_eq!(got_doc.blocks.len(), want_doc.blocks.len());
            assert_eq!(got_doc.alerts.len(), want_doc.alerts.len());
            for (g, w) in got_doc.blocks.iter().zip(want_doc.blocks.iter()) {
                assert_eq!(g.text, w.text);
                assert_eq!(g.sentences, w.sentences);
                assert_eq!(g.map, w.map);
            }
        }
        Ok(())
    }

    #[test]
    fn vale_pool_reuses_sessions_per_terms_and_skips_empty_inputs() -> std::result::Result<(), Box<dyn StdError>> {
        let mut pool = ValePool::new();
        let terms_a = BTreeMap::new();
        let empty = pool.read_batch(&[], &terms_a)?;
        assert!(empty.is_empty());
        assert!(pool.sessions.is_empty());

        let docs_first = pool.read_batch(&["Note that the parser works."], &terms_a)?;
        assert_eq!(docs_first.len(), 1);
        assert_eq!(pool.sessions.len(), 1);

        let docs_second = pool.read_batch(&["Second sentence works."], &terms_a)?;
        assert_eq!(docs_second.len(), 1);
        assert_eq!(pool.sessions.len(), 1);

        let terms_b = BTreeMap::from([("check".to_string(), vec!["audit".to_string()])]);
        let docs_terms = pool.read_batch(&["Run an audit here."], &terms_b)?;
        assert_eq!(docs_terms.len(), 1);
        assert!(docs_terms[0].alerts.iter().any(|alert| alert.check == "Tersely.Terms"));
        assert_eq!(pool.sessions.len(), 2);
        Ok(())
    }
}
