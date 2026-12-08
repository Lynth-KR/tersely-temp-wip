// SPDX-License-Identifier: MIT
//! Shared unit-level utilities for prose and layout rules, and for the fixes that follow them.

use std::sync::LazyLock;

use regex::Regex;

use crate::diagnostic::Finding;
use crate::document::{Unit, View};
use crate::rules::{CheckContext, Rule};

/// Matches the marker of a line comment, such as `//` or `#`.
pub(crate) static LINE_MARKER_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::compile_regex(r"\A(?:/{2,}|//!|#+|-{2,}|;+|%+)\z"));

/// Reports whether `marker` opens a block comment of C or C++.
pub(crate) fn is_block_marker(marker: &str) -> bool {
    matches!(marker, "/*" | "/**" | "/*!")
}

/// Returns each unit that holds sentences on at least one line, with its index.
pub(crate) fn sentence_units(view: &View) -> impl Iterator<Item = (usize, &Unit)> {
    view.units.iter().enumerate().filter(|(_, unit)| unit.holds_sentences() && !unit.lines().is_empty())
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
    if let Some(place) = unit.place(at) {
        out.push(rule.finding(place.line, ctx.column(place.line, place.offset), message));
    }
}
