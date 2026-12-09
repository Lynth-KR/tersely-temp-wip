// SPDX-License-Identifier: MIT
//! These shared unit-level utilities serve the prose and layout rules, and the fixes that follow them.

use std::sync::LazyLock;

use regex::Regex;

use crate::diagnostic::Finding;
use crate::extract::comments::classify::NotProseReason;
use crate::extract::document::{Unit, View};
use crate::rules::{CheckContext, Rule};

/// This pattern matches the marker of a line comment, such as `//` or `#`.
pub(crate) static LINE_MARKER_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::compile_regex(r"\A(?:/{2,}|//!|#+|-{2,}|;+|%+)\z"));

/// Reports a finding of `rule` with `message` on each line of a code file that is not prose for `reason`.
pub(crate) fn report_reason(
    rule: &impl Rule,
    ctx: &CheckContext<'_>,
    out: &mut Vec<Finding>,
    reason: NotProseReason,
    message: &'static str,
) {
    let Some(cc) = ctx.code() else {
        return;
    };
    for (&number, &found) in &cc.classified.not_prose {
        if found == reason {
            out.push(rule.finding(number, 1, message));
        }
    }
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
        out.push(rule.finding(place.line(), ctx.column(place.line(), place.offset()), message));
    }
}
