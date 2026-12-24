// SPDX-License-Identifier: MIT
//! This module implements the `comment-annotation` rule.
//! It checks the form of a comment annotation, such as `TODO: text`.

use std::ops::Range;

use crate::outcome::diagnostic::{Explanation, Finding, FixKind, RuleDoc, RuleScope};
use crate::parse::AnnotationSeparator;
use crate::rules::{CheckContext, Rule};
use crate::text::position::{ByteInLine, CharCount};

/// This rule reports a comment annotation in another form than its keyword in capitals, a colon, a blank and its text.
pub(crate) struct CommentAnnotation;

struct AnnotationEdit {
    length: CharCount,
    replacement: String,
    fix_kind: FixKind,
}

/// Builds a replacement edit from a source range that the parse layer verified as contiguous in `line`.
fn range_edit(
    line: &str,
    range: Option<&Range<ByteInLine>>,
    replacement: String,
    fix_kind: FixKind,
) -> Option<AnnotationEdit> {
    let range = range?;
    let slice = line.get(range.start.get()..range.end.get())?;
    Some(AnnotationEdit { length: CharCount::of(slice), replacement, fix_kind })
}

fn missing_text_message(head: &str) -> String {
    format!("the comment annotation `{head}` has no text: write what it asks for")
}

fn missing_colon_message(head: &str) -> String {
    format!("no colon after `{head}`: write a colon and a blank before the text of the annotation")
}

impl Rule for CommentAnnotation {
    fn id(&self) -> &'static str {
        "comment-annotation"
    }

    fn description(&self) -> &'static str {
        "A comment annotation, such as `TODO`, without its keyword in capitals, a colon, a blank and its text."
    }

    fn scope(&self) -> RuleScope {
        RuleScope::CommentsOnly
    }

    fn fix_kind(&self) -> FixKind {
        FixKind::Unsafe
    }

    fn doc(&self) -> RuleDoc {
        RuleDoc {
            file_name: "a.py",
            bad_example: "# todo: retry after a reconnect.\nx = 1\n".to_string(),
            good_example: "# TODO: Retry after a reconnect.\nx = 1\n".to_string(),
            explanation: Explanation {
                coverage: &[
                    "The rule reports an annotation at the start of a line in another form than `TODO: text` or `TODO(owner): text`.",
                    "The keywords are `TODO`, `FIXME`, `XXX`, `HACK`, `OPTIMIZE`, `REVIEW`, `NOTE` and `BUG`.",
                    "",
                    "These forms are findings:",
                    "",
                    "- `todo:` in small letters",
                    "- `TODO text` without a colon",
                    "- `TODO:text` without a blank",
                    "- `TODO:` without text on its line or the next one",
                    "",
                    "Only `TODO` and `FIXME` count in small letters, and only before a colon or an owner, because the other keywords are words of prose.",
                    "In Go, `TODO(uid) text` needs no colon, because `go/doc` reads a note with or without it.",
                ],
                reason: &[
                    "Tersely requires one form for every comment.",
                    "Other linters check the form of an annotation too, such as Ruff (`TD`) and `RuboCop`.",
                ],
                resolution: &[
                    "- Write the keyword in capitals, then a colon, a blank and the text.",
                    "- If the annotation has no text, write what it asks for.",
                    "",
                    "`tersely check --fix` alone writes the blank after the colon.",
                    "The capitals and the colon need `--unsafe-fixes`.",
                    "The rule writes no colon before a mark, such as the dash of `FIXME - text`, or before a text on the next line.",
                ],
            },
        }
    }

    fn check(&self, ctx: &CheckContext<'_>, findings: &mut Vec<Finding>) {
        let Some(comments) = ctx.comment_context() else {
            return;
        };
        for annotation in comments.annotations {
            let line = ctx.measured_lines.get(annotation.number.index()).map_or("", String::as_str);
            let head =
                line.get(annotation.keyword_start.get()..annotation.head_end.get()).unwrap_or(&annotation.keyword);
            let uppercase_keyword = annotation.keyword.to_ascii_uppercase();
            let (message, edit) = if annotation.keyword == uppercase_keyword {
                match annotation.separator {
                    AnnotationSeparator::ColonWithText { has_blank_after: true } => continue,
                    AnnotationSeparator::ColonWithText { has_blank_after: false } => (
                        format!("no blank after `{head}:`: write a blank before the text of the annotation"),
                        range_edit(line, annotation.head_with_colon_range.as_ref(), format!("{head}: "), FixKind::Safe),
                    ),
                    AnnotationSeparator::ColonAlone => {
                        if annotation.has_continuation_line {
                            continue;
                        }
                        (missing_text_message(head), None)
                    }
                    AnnotationSeparator::Whitespace { starts_with_alphanumeric } => {
                        // `noteMarker` of `go/doc` (go1.27.4) reads `MARKER(uid)` with or without a colon.
                        if annotation.is_go_note {
                            continue;
                        }
                        // A colon does not remove a mark that opens the text, such as the dash of `FIXME - text`.
                        // So the author repairs that form.
                        (
                            missing_colon_message(head),
                            starts_with_alphanumeric
                                .then(|| {
                                    range_edit(
                                        line,
                                        annotation.head_range.as_ref(),
                                        format!("{head}:"),
                                        FixKind::Unsafe,
                                    )
                                })
                                .flatten(),
                        )
                    }
                    AnnotationSeparator::None => {
                        if !annotation.has_continuation_line {
                            (missing_text_message(head), None)
                        } else if annotation.is_go_note {
                            continue;
                        } else {
                            (missing_colon_message(head), None)
                        }
                    }
                }
            } else {
                (
                    format!(
                        "the keyword `{}` of a comment annotation: write `{uppercase_keyword}` in capitals",
                        annotation.keyword
                    ),
                    range_edit(line, annotation.keyword_range.as_ref(), uppercase_keyword, FixKind::Unsafe),
                )
            };
            let mut finding =
                self.finding(annotation.number, ctx.column(annotation.number, annotation.keyword_start), message);
            if let Some(edit) = edit {
                finding.length = edit.length;
                finding.replacement = Some(edit.replacement);
                finding.fix = edit.fix_kind;
            } else {
                finding.fix = FixKind::None;
            }
            findings.push(finding);
        }
    }
}
