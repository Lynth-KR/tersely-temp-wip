// SPDX-License-Identifier: MIT
//! This module implements the `empty-comment` rule, which reports a comment without text.

use crate::outcome::diagnostic::{Explanation, Finding, FixKind, RuleDoc, RuleScope};
use crate::parse::{CommentShape, ProseMap, Unit};
use crate::rules::{CheckContext, Rule};

/// This rule reports a comment whose lines contain no text, such as `//` alone, `/** */` or an empty docstring.
/// An empty line inside a comment with text separates its paragraphs, so the rule judges each comment whole.
/// An empty comment after code stays, because authors place one there to prevent a formatter from joining two lines.
pub(crate) struct EmptyComment;

/// Reports whether `prose` overlaps any source range of `comment`.
/// A doc reader can read bytes that extraction stripped as a margin, such as `*` in a Go block doc comment.
fn comment_contains_prose(comment: &CommentShape, prose: &ProseMap) -> bool {
    prose.units.iter().flat_map(Unit::lines).any(|span| {
        comment.lines.iter().any(|line| {
            line.number == span.line_number
                && span.start < line.comment_with_syntax.end
                && span.end > line.comment_with_syntax.start
        })
    })
}

/// Reports whether `comment` contains no text in the lines `lines` and produces no prose in `prose`.
/// The index of a line in `lines` is its line number minus 1.
/// A line outside `lines` counts as text, so the rule reports no comment that it cannot read.
pub(crate) fn is_empty_comment(comment: &CommentShape, lines: &[impl AsRef<str>], prose: &ProseMap) -> bool {
    let has_only_empty_lines = comment.lines.iter().all(|line| {
        lines
            .get(line.number.index())
            .and_then(|source| source.as_ref().get(line.uncommented_text.start.get()..line.uncommented_text.end.get()))
            .is_some_and(|text| text.trim().is_empty())
    });
    has_only_empty_lines && !comment_contains_prose(comment, prose)
}

impl Rule for EmptyComment {
    fn id(&self) -> &'static str {
        "empty-comment"
    }

    fn description(&self) -> &'static str {
        "A comment without text on lines of its own, such as `//` alone, `/** */` or an empty docstring."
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
            bad_example: "x = 1\n#\ny = 2\n".to_string(),
            good_example: "x = 1\ny = 2\n".to_string(),
            explanation: Explanation {
                coverage: &[
                    "The rule reports a comment on lines of its own that contains no text, such as `//` alone or `/* */`.",
                    "An empty `/** */` or an empty docstring is a finding only if `[doc-formats]` names a format of its language.",
                    "",
                    "These lines are no findings:",
                    "",
                    "- An empty comment after code, because it prevents a formatter from joining the line to the next one",
                    "- An empty line inside a comment with text, because it separates two paragraphs",
                ],
                reason: &[
                    "A comment without text says nothing.",
                    "Clippy (`empty_docs`) and `RuboCop` (`Layout/EmptyComment`) report it too.",
                ],
                resolution: &[
                    "- Delete the comment.",
                    "- Write what the comment means.",
                    "",
                    "The unsafe fix deletes the comment with its lines.",
                    "It deletes no docstring, and no comment that shares a line with code.",
                ],
            },
        }
    }

    fn check(&self, ctx: &CheckContext<'_>, findings: &mut Vec<Finding>) {
        let Some(comments) = ctx.comment_context() else {
            return;
        };
        for comment in comments.comment_shapes {
            let Some(first_line) = comment.lines.first() else {
                continue;
            };
            if comment.follows_code || !is_empty_comment(comment, ctx.measured_lines, ctx.prose) {
                continue;
            }
            findings.push(self.finding(
                first_line.number,
                ctx.column(first_line.number, first_line.comment_with_syntax.start),
                "an empty comment: delete it, or write what it means",
            ));
        }
    }
}
