// SPDX-License-Identifier: MIT
//! Shared unit-level utilities for prose and layout rules, and for the fixes that follow them.

use std::collections::{BTreeMap, HashSet};
use std::sync::OnceLock;

use regex::Regex;

use crate::diagnostic::Finding;
use crate::document::{Unit, View};
use crate::rules::Rule;

/// The closing marks that can follow the stop of a sentence.
const CLOSERS: &str = r#"["')\]`*_]*"#;

fn sentence_stop_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(&format!(r"[.!?:]{CLOSERS}\z")))
}

fn line_stop_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(&format!(r"[.!?]{CLOSERS}\z")))
}

fn url_end_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"<?[a-z][a-z0-9+.-]*://\S+\z"))
}

/// Matches the marker of a line comment, such as `//` or `#`.
pub(crate) fn line_marker_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"\A(?:/{2,}|//!|#+|-{2,}|;+|%+)\z"))
}

/// Matches what leads the first line of a Markdown block: indentation, quote marks and a list marker.
pub(crate) fn line_lead_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"\A[ \t]*(?:>[ \t]?)*(?:(?:[-*+]|\d{1,9}[.)])[ \t]+(?:\[[ xX]\][ \t]+)?)?"))
}

/// Matches what leads each later line of a Markdown block: indentation and quote marks.
pub(crate) fn continuation_lead_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"\A[ \t]*(?:>[ \t]?)*[ \t]*"))
}

/// Reports whether `marker` opens a block comment of C or C++.
pub(crate) fn is_block_marker(marker: &str) -> bool {
    matches!(marker, "/*" | "/**" | "/*!")
}

/// Reports whether `unit` ends with a sentence stop or a URL in its last source line `last_line`.
pub(crate) fn ends_with_stop(unit: &Unit, last_line: usize) -> bool {
    if sentence_stop_re().is_match(unit.text.trim_end()) {
        return true;
    }
    let raw = unit.raw.get(&last_line).map_or("", |(s, _)| s.as_str());
    url_end_re().is_match(raw.trim_end())
}

/// Returns the source lines of `unit` whose text ends with a sentence stop.
pub(crate) fn lines_ending_with_stop(unit: &Unit) -> HashSet<usize> {
    let mut texts: BTreeMap<usize, String> = BTreeMap::new();
    for (ch, place) in unit.text.chars().zip(&unit.places) {
        if let Some((line, _)) = place {
            texts.entry(*line).or_default().push(ch);
        }
    }
    texts.into_iter().filter(|(_, text)| line_stop_re().is_match(text.trim_end())).map(|(line, _)| line).collect()
}

/// Returns each unit that holds sentences on at least one line, with its index and its source lines.
pub(crate) fn sentence_units(view: &View) -> impl Iterator<Item = (usize, &Unit, Vec<usize>)> {
    view.units.iter().enumerate().filter_map(|(index, unit)| {
        if !unit.holds_sentences() {
            return None;
        }
        let numbers = unit.line_numbers();
        if numbers.is_empty() { None } else { Some((index, unit, numbers)) }
    })
}

/// Returns the `(line, column)` of the start and of the end of each sentence of `unit`.
pub(crate) fn sentence_spans(unit: &Unit) -> Vec<((usize, usize), (usize, usize))> {
    unit.sentences.iter().map(|&(start, end)| (unit.place(start), unit.end_place(end))).collect()
}

/// Converts a UTF-8 byte index into a character index using an optional precomputed map.
pub(crate) fn char_index_at(byte_index: usize, map: Option<&[usize]>) -> usize {
    match map {
        None => byte_index,
        Some(bc) => bc[byte_index],
    }
}

/// Emits a finding at the source place of `char_idx` within `unit`.
pub(crate) fn push_unit_finding(
    out: &mut Vec<Finding>,
    unit: &Unit,
    char_idx: usize,
    rule: &impl Rule,
    message: String,
) {
    let (line, column) = unit.place(char_idx);
    if line > 0 {
        out.push(rule.finding(line, column, message));
    }
}
