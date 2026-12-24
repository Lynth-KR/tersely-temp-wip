// SPDX-License-Identifier: MIT
//! This module implements the `aligned` rule, which catches tables in plain comments.

use crate::outcome::diagnostic::{Explanation, Finding, RuleDoc, RuleScope};
use crate::parse::Skip;
use crate::rules::{CheckContext, Rule};
use crate::text::position::{CharColumn, LineNumber};

/// This rule reports each run of lines of plain comments that form a table.
pub(crate) struct Aligned;

impl Rule for Aligned {
    fn id(&self) -> &'static str {
        "aligned"
    }

    fn description(&self) -> &'static str {
        "A table in a plain comment, which no rule of prose reads."
    }

    fn scope(&self) -> RuleScope {
        RuleScope::CommentsOnly
    }

    fn doc(&self) -> RuleDoc {
        RuleDoc {
            file_name: "a.py",
            bad_example: "# The arms:\n#   plain   the maps of the example\n#   flat    one array\nx = 1\n".to_string(),
            good_example:
                "# The arms:\n# - `plain` retains the maps of the example.\n# - `flat` retains one array.\nx = 1\n"
                    .to_string(),
            explanation: Explanation {
                coverage: &[
                    "The rule reports two or more rows of a plain comment whose blanks align in a column of two spaces or more.",
                    "It also reports a table of Markdown in a plain comment.",
                    "The rule `table` reports a table in a document, or in a doc comment whose format `[doc-formats]` names.",
                    "",
                    "These texts form no column:",
                    "",
                    "- The text after a list marker",
                    "- A match of `block-ignores` or `token-ignores`",
                ],
                reason: &["No rule of prose reads a table, so prose in it escapes every rule of prose."],
                resolution: &[
                    "- Write prose as sentences or as a list.",
                    "- Put code in a fence.",
                    "- Put a table of data between `tersely-off[aligned]: <why it must be a table>` and `tersely-on`.",
                    "- Put prose that is no table between `tersely-not[aligned]: <why it is prose>` and `tersely-on`, and every rule reads it.",
                ],
            },
        }
    }

    fn check(&self, ctx: &CheckContext<'_>, findings: &mut Vec<Finding>) {
        let Some(comments) = ctx.comment_context() else {
            return;
        };
        let message = "a table or text in aligned columns, which no rule of prose reads: write it as sentences or as a list, put code in a fence, or, if it must be a table, place it between `tersely-off[aligned]: <why it must be a table>` and `tersely-on`; if the text is prose, put it between `tersely-not[aligned]: <why it is prose>` and `tersely-on`";
        // A run of lines that form a table can start at the first line of the file.
        let mut previous_number: Option<LineNumber> = None;
        for (&number, &reason) in comments.skips {
            if reason != Skip::Aligned
                || comments.comment_lines.get(&number).is_none_or(|comment| comment.trimmed_uncommented_text.is_empty())
            {
                continue;
            }
            if previous_number.is_none_or(|line| number != line.next()) {
                findings.push(self.finding(number, CharColumn::FIRST, message));
            }
            previous_number = Some(number);
        }
    }
}
