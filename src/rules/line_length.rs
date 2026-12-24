// SPDX-License-Identifier: MIT
//! This module implements the `line-length` layout rule, which checks the maximum columns in comments and documents.

use std::collections::BTreeMap;

use crate::outcome::diagnostic::{Explanation, Finding, RuleDoc, RuleScope};
use crate::parse::{Skip, Unit};
use crate::rules::report::sentence_units;
use crate::rules::{CheckContext, Rule};
use crate::text::position::{ByteInLine, CharColumn, LineNumber};
use crate::text::words::WORD_OR_CODE_SPAN_RE;

/// This rule reports lines exceeding the configured column limit when a word crosses the boundary.
pub(crate) struct LineLength;

/// This struct stores the first word that ends past the width and its index in the scanned text.
struct CrossingWord<'a> {
    word_index: usize,
    word: &'a str,
}

/// Finds the first word of `rest` that ends past `width` when `rest` starts at the character `start_chars`.
fn crossing_word(rest: &str, start_chars: usize, width: usize) -> Option<CrossingWord<'_>> {
    let (mut ended_chars, mut cursor_byte) = (0, 0);
    for (word_index, matched) in WORD_OR_CODE_SPAN_RE.find_iter(rest).enumerate() {
        ended_chars += rest[cursor_byte..matched.end()].chars().count();
        cursor_byte = matched.end();
        if start_chars + ended_chars > width {
            return Some(CrossingWord { word_index, word: matched.as_str() });
        }
    }
    None
}

/// Returns the byte offset where the content of the line `number` of `unit` starts, after the markers of a list and a
/// block quote.
/// The result is `None` on a line with a head, such as `@param x`, because a break can precede a word of the head too.
fn content_start_after_markers(unit: &Unit, number: LineNumber) -> Option<ByteInLine> {
    if unit.first_line() == Some(number) && unit.follows_head() {
        return None;
    }
    unit.content_start_of_line(number)
}

/// Reports whether a break before a word of `line` shortens the line to `width`.
/// Only the text from `content_start` can move to a new line.
/// The function assumes that as many characters precede the content of the new line as the content of `line`.
/// No break fixes a line whose first word crosses the width, or a word longer than the width, such as a URL.
fn is_breakable(line: &str, content_start: ByteInLine, width: usize) -> bool {
    let Some((text_before_content, content)) = line.split_at_checked(content_start.get().min(line.len())) else {
        return false;
    };
    let chars_before_content = text_before_content.chars().count();
    crossing_word(content, chars_before_content, width).is_some_and(|CrossingWord { word_index, word }| {
        word_index > 0 && chars_before_content + word.chars().count() <= width
    })
}

/// Returns the byte offset where the content of `line` starts, after the blanks at `blank_start`.
fn content_start_after_blanks(line: &str, blank_start: ByteInLine) -> ByteInLine {
    let line_tail = line.get(blank_start.get()..).unwrap_or_default();
    blank_start + (line_tail.len() - line_tail.trim_start().len())
}

fn check_markdown(ctx: &CheckContext<'_>, findings: &mut Vec<Finding>, width: usize) {
    for (_, unit) in sentence_units(ctx.prose) {
        for number in unit.line_numbers() {
            let line = ctx.measured_lines[number.index()].trim_end();
            let line_chars = line.chars().count();
            if line_chars <= width {
                continue;
            }
            let content_start = content_start_after_markers(unit, number)
                .unwrap_or_else(|| content_start_after_blanks(line, ByteInLine::ZERO));
            if !is_breakable(line, content_start, width) {
                continue;
            }
            findings.push(LineLength.finding(
                number,
                CharColumn::FIRST,
                format!("a line of {line_chars} columns, more than {width}: break it"),
            ));
        }
    }
}

fn check_comments(ctx: &CheckContext<'_>, findings: &mut Vec<Finding>) {
    let Some(comments) = ctx.comment_context() else {
        return;
    };
    let width = ctx.options.line_length;
    // Several units can share a line.
    // The first of them on the line decides where the text of the line starts.
    let mut first_units: BTreeMap<LineNumber, &Unit> = BTreeMap::new();
    for unit in ctx.prose.units.iter().filter(|unit| !unit.is_directive_reason) {
        for number in unit.line_numbers() {
            first_units
                .entry(number)
                .and_modify(|first_unit| {
                    if unit.first_byte_on_line(number) < first_unit.first_byte_on_line(number) {
                        *first_unit = unit;
                    }
                })
                .or_insert(unit);
        }
    }
    for (number, comment) in comments.non_directive_lines() {
        if comments.skips.get(&number) == Some(&Skip::Code) || comment.is_code {
            continue;
        }
        let line = ctx.measured_lines[number.index()].trim_end();
        let line_chars = line.chars().count();
        if line_chars <= width {
            continue;
        }
        // The text of a line without a unit of prose, such as a banner, starts after the comment syntax.
        let content_start = first_units
            .get(&number)
            .and_then(|unit| content_start_after_markers(unit, number))
            .unwrap_or_else(|| content_start_after_blanks(line, comment.uncommented_text.start));
        if !is_breakable(line, content_start, width) {
            continue;
        }
        findings.push(LineLength.finding(
            number,
            CharColumn::FIRST,
            format!("a line of {line_chars} columns, more than {width}: break it"),
        ));
    }
}

impl Rule for LineLength {
    fn id(&self) -> &'static str {
        "line-length"
    }

    fn description(&self) -> &'static str {
        "A line that is longer than `line-length` in a comment, or than `document-line-length` in a document."
    }

    fn scope(&self) -> RuleScope {
        RuleScope::Prose
    }

    fn doc(&self) -> RuleDoc {
        RuleDoc {
            file_name: "a.py",
            bad_example: format!("# {}.\n", ["abcd"; 25].join(" ")),
            good_example: format!("# Abcd {}\n# abcd abcd.\n", ["abcd"; 22].join(" ")),
            explanation: Explanation {
                coverage: &[
                    "The rule reports a line of a comment that is longer than `line-length`, 120 columns by default.",
                    "It reports a line of a document only if `document-line-length` sets a width.",
                    "",
                    "These lines are no findings:",
                    "",
                    "- A line that a line break cannot shorten, such as a line with a long URL",
                    "- A line whose code reaches the limit before its comment starts",
                    "- Code in a comment, such as a line in a fence or after a prompt",
                    "- A directive of Tersely on a line of its own",
                    "- A heading, a table or code of a document",
                ],
                reason: &[
                    "If `line-length` is the width of the code formatter, the comments and the code have the same width.",
                ],
                resolution: &[
                    "- Break the line at a word before the limit.",
                    "- Move a comment after code to a line of its own above the code.",
                ],
            },
        }
    }

    fn check(&self, ctx: &CheckContext<'_>, findings: &mut Vec<Finding>) {
        if ctx.is_document() {
            if let Some(width) = ctx.options.document_line_length {
                check_markdown(ctx, findings, width);
            }
        } else {
            check_comments(ctx, findings);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::parse::{CommentForm, CommentKind, Language, LineCommentKind, ProseMap};
    use crate::rules::{CommentContext, CommentLine, Input, InputKind, RuleOptions, active_rules, run_rules};

    #[test]
    fn line_length_counts_unicode_columns() {
        let line = format!("# {} {}", "é".repeat(5), "ab");
        let line_len = ByteInLine::new(line.len());
        let lines = vec![line];
        let mut comments = BTreeMap::new();
        comments.insert(
            LineNumber::FIRST,
            CommentLine {
                comment_with_syntax: ByteInLine::ZERO..line_len,
                uncommented_text: ByteInLine::new(1)..line_len,
                trimmed_uncommented_text: format!("{} ab", "é".repeat(5)),
                starts_with_ignored_block: false,
                doc_marker: None,
                form: CommentForm::Line(LineCommentKind::Hash),
                is_code: false,
                follows_code: false,
                kind: CommentKind::Plain,
            },
        );
        let directives = BTreeSet::new();
        let skips = BTreeMap::new();
        let view = ProseMap::default();
        let ctx = CheckContext {
            measured_lines: &lines,
            prose: &view,
            options: RuleOptions { line_length: 9, ..RuleOptions::default() },
            input: Input::Code(CommentContext {
                comment_lines: &comments,
                annotations: &[],
                directive_lines: &directives,
                skips: &skips,
                reader_findings: &[],
                language: Some(Language::Python),
                tool_directive_lines: &BTreeSet::new(),
                exceptions: &BTreeMap::new(),
                unreasoned_lint_attributes: &[],
                comment_shapes: &[],
            }),
        };
        let enabled = active_rules(|id| id == "line-length", InputKind::Code);
        let findings = run_rules(&ctx, &enabled);
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].message, "a line of 10 columns, more than 9: break it");
    }
}
