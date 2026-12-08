// SPDX-License-Identifier: MIT
//! Shared unit-level utilities for prose and layout rules, and for the fixes that follow them.

use std::collections::{BTreeMap, HashSet};
use std::sync::LazyLock;

use regex::Regex;

use crate::diagnostic::Finding;
use crate::document::{Unit, View};
use crate::rules::{CheckContext, Rule};

/// The closing marks that can follow the stop of a sentence.
const CLOSERS: &str = r#"["')\]`*_]*"#;

static SENTENCE_STOP_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(&format!(r"[.!?:]{CLOSERS}\z")));

static LINE_STOP_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(&format!(r"[.!?]{CLOSERS}\z")));

static URL_END_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"<?[a-z][a-z0-9+.-]*://\S+\z"));

/// Matches the marker of a line comment, such as `//` or `#`.
pub(crate) static LINE_MARKER_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::compile_regex(r"\A(?:/{2,}|//!|#+|-{2,}|;+|%+)\z"));

/// Reports whether `marker` opens a block comment of C or C++.
pub(crate) fn is_block_marker(marker: &str) -> bool {
    matches!(marker, "/*" | "/**" | "/*!")
}

/// Reports whether `unit` ends with a sentence stop or a URL in its last source line `last_line`.
pub(crate) fn ends_with_stop(unit: &Unit, last_line: usize) -> bool {
    if SENTENCE_STOP_RE.is_match(unit.text.trim_end()) {
        return true;
    }
    let raw = unit.raw.get(&last_line).map_or("", |(s, _)| s.as_str());
    URL_END_RE.is_match(raw.trim_end())
}

/// Returns the source lines of `unit` whose text ends with a sentence stop.
pub(crate) fn lines_ending_with_stop(unit: &Unit) -> HashSet<usize> {
    let mut texts: BTreeMap<usize, String> = BTreeMap::new();
    for (at, ch) in unit.text.char_indices() {
        if let Some((line, _)) = unit.places[at] {
            texts.entry(line).or_default().push(ch);
        }
    }
    texts.into_iter().filter(|(_, text)| LINE_STOP_RE.is_match(text.trim_end())).map(|(line, _)| line).collect()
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

/// Emits a finding at the source place of the byte `at` within `unit`.
pub(crate) fn push_unit_finding(
    ctx: &CheckContext<'_>,
    out: &mut Vec<Finding>,
    unit: &Unit,
    at: usize,
    rule: &impl Rule,
    message: String,
) {
    let (line, offset) = unit.place(at);
    if line > 0 {
        out.push(rule.finding(line, ctx.column(line, offset), message));
    }
}
