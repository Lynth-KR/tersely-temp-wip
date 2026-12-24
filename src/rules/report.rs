// SPDX-License-Identifier: MIT
//! These shared functions select sentence units and report findings from skip maps and prose units.

use crate::outcome::diagnostic::Finding;
use crate::parse::{ProseMap, Skip, Unit, UnitBytes};
use crate::rules::{CheckContext, Rule};
use crate::text::position::{ByteOffset, CharColumn, LineNumber};

/// Reports a finding of `rule` with `message` on each line of a code file that is not prose for `reason`.
pub(super) fn report_skip_lines(
    rule: &impl Rule,
    ctx: &CheckContext<'_>,
    findings: &mut Vec<Finding>,
    reason: Skip,
    message: &'static str,
) {
    let Some(comments) = ctx.comment_context() else {
        return;
    };
    for (&number, &skip_reason) in comments.skips {
        if skip_reason == reason {
            findings.push(rule.finding(number, CharColumn::FIRST, message));
        }
    }
}

/// Reports one finding of `rule` at the first line of each run of lines that the reader skipped for `reason`.
/// It reads a document and the comments of a code file alike.
pub(super) fn report_skip_runs(
    rule: &impl Rule,
    ctx: &CheckContext<'_>,
    findings: &mut Vec<Finding>,
    reason: Skip,
    message: &'static str,
) {
    let mut previous_number: Option<LineNumber> = None;
    for (&number, &skip_reason) in ctx.skips() {
        if skip_reason != reason {
            continue;
        }
        if previous_number.is_none_or(|line| number != line.next()) {
            findings.push(rule.finding(number, CharColumn::FIRST, message));
        }
        previous_number = Some(number);
    }
}

/// Returns each unit that contains sentences on at least one line, with its index.
pub(super) fn sentence_units(prose: &ProseMap) -> impl Iterator<Item = (usize, &Unit)> {
    prose.units.iter().enumerate().filter(|(_, unit)| unit.has_sentence_scope() && !unit.lines().is_empty())
}

/// Reports a finding of `rule` at the source place of `at` within `unit`.
pub(super) fn push_unit_finding(
    rule: &impl Rule,
    ctx: &CheckContext<'_>,
    findings: &mut Vec<Finding>,
    unit: &Unit,
    at: ByteOffset<UnitBytes>,
    message: String,
) {
    if let Some(place) = unit.place(at) {
        findings.push(rule.finding_at(ctx, place, message));
    }
}
