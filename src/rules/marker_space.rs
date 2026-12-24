// SPDX-License-Identifier: MIT
//! This module implements the `marker-space` rule.
//! The rule requires a blank between the marker of a line comment and its text.

use crate::outcome::diagnostic::{Explanation, Finding, FixKind, RuleDoc, RuleScope};
use crate::parse::CommentKind;
use crate::rules::{CheckContext, Rule};
use crate::text::position::CharCount;

/// This rule reports a line of a plain line comment whose text follows its marker without a blank.
pub(crate) struct MarkerSpace;

impl Rule for MarkerSpace {
    fn id(&self) -> &'static str {
        "marker-space"
    }

    fn description(&self) -> &'static str {
        "A line comment whose text follows its marker without a blank, such as `//text` or `## text`."
    }

    fn scope(&self) -> RuleScope {
        RuleScope::CommentsOnly
    }

    fn fix_kind(&self) -> FixKind {
        FixKind::Safe
    }

    fn doc(&self) -> RuleDoc {
        RuleDoc {
            file_name: "a.py",
            bad_example: "#Count the rows.\nx = 1\n".to_string(),
            good_example: "# Count the rows.\nx = 1\n".to_string(),
            explanation: Explanation {
                coverage: &[
                    "The rule reports a line of a plain line comment whose text follows its marker (`//`, `#` or `--`) without a blank.",
                    "Examples are `//text` and `## Title`.",
                    "A banner, text that looks like code and a directive of another tool are no findings.",
                ],
                reason: &[
                    "Tersely requires one form for every comment.",
                    "Other linters require the blank too, such as pycodestyle (E262, E265 and E266) and cpplint.",
                ],
                resolution: &[
                    "- Put a blank between the marker and the text.",
                    "- If the comment is a doc comment, such as `/// text`, name its format in `[doc-formats]`.",
                    "",
                    "If a letter or a digit follows the marker, the safe fix puts the blank there.",
                    "The rule has no fix for another character, such as the second `#` of `## Title`.",
                    "There, only the author knows whether `# ## Title` or `# Title` is right.",
                ],
            },
        }
    }

    fn check(&self, ctx: &CheckContext<'_>, findings: &mut Vec<Finding>) {
        let Some(comments) = ctx.comment_context() else {
            return;
        };
        for (number, comment) in comments.non_directive_lines() {
            // A doc comment follows its doc format.
            // A line that a judgment or another tool reads contains no prose.
            // A match of `block-ignores` can be a directive that its tool reads only without a blank before it.
            if comment.kind != CommentKind::Plain
                || !comment.form.is_line()
                || comment.trimmed_uncommented_text.is_empty()
                || comment.starts_with_ignored_block
                || comments.skips.contains_key(&number)
                || comments.tool_directive_lines.contains(&number)
            {
                continue;
            }
            let Some(line) = ctx.measured_lines.get(number.index()) else {
                continue;
            };
            let marker_start = comment.comment_with_syntax.start;
            let uncommented_start = comment.uncommented_text.start;
            let Some(marker) = line.get(marker_start.get()..uncommented_start.get()) else {
                continue;
            };
            let Some(after) = line.get(uncommented_start.get()..comment.uncommented_text.end.get()) else {
                continue;
            };
            let Some(next) = after.chars().next() else {
                continue;
            };
            if next.is_whitespace() {
                continue;
            }
            let mut finding = self.finding(
                number,
                ctx.column(number, marker_start),
                format!("no blank after the marker `{marker}`: put a blank between `{marker}` and the text"),
            );
            // If a letter or digit follows the marker, a blank after the marker is the only fix.
            // For any other character, the author can also mean to delete it, as with the second `#` in `## Title`.
            if next.is_alphanumeric() {
                finding.length = CharCount::of(marker);
                finding.replacement = Some(format!("{marker} "));
            } else {
                finding.fix = FixKind::None;
            }
            findings.push(finding);
        }
    }
}
