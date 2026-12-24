// SPDX-License-Identifier: MIT
//! This file runs the active rules on a file that `pipeline.rs` read, and settles the directives.

use std::collections::BTreeSet;

use crate::outcome::diagnostic::Finding;
use crate::parse::{Language, Parsed};
use crate::rules::{CheckContext, CommentContext, Input, active_rules, comment_lines, run_rules};
use crate::settings::config::Config;
use crate::settings::suppress::{settle, strip_inline_directives, suppressions};
use crate::text::position::LineNumber;

/// Runs built-in comment rules on a source file of the language `language` that the parse layer read as `parsed`.
/// It merges `prose_findings` and settles directives.
pub(crate) fn source_findings(
    parsed: &Parsed,
    lines: &[String],
    language: Option<Language>,
    config: &Config,
    prose_findings: Vec<Finding>,
) -> Vec<Finding> {
    let parsed_suppressions = suppressions(&parsed.directives);
    // A directive after the prose of a line covers the line.
    // The findings and the width of the line are those of the line without the directive.
    let measured_lines = strip_inline_directives(&parsed.directives, lines);
    let directive_numbers: BTreeSet<LineNumber> =
        parsed.directives.iter().filter(|directive| !directive.is_inline()).map(|directive| directive.number).collect();
    let comment_line_by_number = comment_lines(parsed, lines);
    let ctx = CheckContext {
        measured_lines: &measured_lines,
        prose: &parsed.prose,
        options: config.rule_options(),
        input: Input::Code(CommentContext {
            comment_lines: &comment_line_by_number,
            annotations: &parsed.annotations,
            directive_lines: &directive_numbers,
            skips: &parsed.skips,
            reader_findings: &parsed.findings,
            language,
            tool_directive_lines: &parsed.tool_directive_lines,
            exceptions: &parsed.exceptions,
            unreasoned_lint_attributes: &parsed.unreasoned_lint_attributes,
            comment_shapes: &parsed.comments,
        }),
    };
    let enabled_rules = active_rules(|rule| config.runs(rule), ctx.input.kind());
    let mut findings = prose_findings;
    findings.extend(run_rules(&ctx, &enabled_rules));

    let mut settled_findings = settle(
        findings,
        &parsed_suppressions.directives,
        parsed_suppressions.problems,
        |rule| config.runs(rule),
        config.use_directives,
        &parsed.overridden_judgments,
    );
    settled_findings.sort_unstable();
    settled_findings.dedup();
    settled_findings
}

/// Computes all findings for a Markdown or reStructuredText file, which the parse layer read as `parsed`, settles
/// directives, and sorts unique results.
pub(crate) fn document_findings(
    lines: &[String],
    parsed: &Parsed,
    prose_findings: Vec<Finding>,
    config: &Config,
) -> Vec<Finding> {
    let parsed_suppressions = suppressions(&parsed.directives);
    let measured_lines = strip_inline_directives(&parsed.directives, lines);

    let ctx = CheckContext {
        measured_lines: &measured_lines,
        prose: &parsed.prose,
        options: config.rule_options(),
        input: Input::Document { reader_findings: &parsed.findings, skips: &parsed.skips },
    };
    let enabled_rules = active_rules(|rule| config.runs(rule), ctx.input.kind());
    let mut findings = prose_findings;
    findings.extend(run_rules(&ctx, &enabled_rules));

    let mut settled_findings = settle(
        findings,
        &parsed_suppressions.directives,
        parsed_suppressions.problems,
        |rule| config.runs(rule),
        config.use_directives,
        &parsed.overridden_judgments,
    );
    settled_findings.sort_unstable();
    settled_findings.dedup();
    settled_findings
}
