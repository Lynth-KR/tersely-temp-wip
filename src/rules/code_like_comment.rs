// SPDX-License-Identifier: MIT
//! This module implements the `code-like-comment` rule, which reports the lines of a plain comment that look like code.

use crate::outcome::diagnostic::{Explanation, Finding, RuleDoc, RuleScope};
use crate::parse::Skip;
use crate::rules::report::report_skip_runs;
use crate::rules::{CheckContext, Rule};

/// This rule reports each run of lines of plain comments that have the form of code.
/// The judgment reads only that form, so the text can also be a formula, a diagram, a name or a value.
/// No rule of prose reads such a line, because the judgment excludes it from the prose.
pub(crate) struct CodeLikeComment;

impl Rule for CodeLikeComment {
    fn id(&self) -> &'static str {
        "code-like-comment"
    }

    fn description(&self) -> &'static str {
        "A plain comment that looks like code."
    }

    fn scope(&self) -> RuleScope {
        RuleScope::CommentsOnly
    }

    fn doc(&self) -> RuleDoc {
        RuleDoc {
            file_name: "a.py",
            bad_example: "# total = compute(items)\n# if total > limit:\n#     raise ValueError(total)\nx = 1\n"
                .to_string(),
            good_example: "# The total stays under the limit.\nx = 1\n".to_string(),
            explanation: Explanation {
                coverage: &[
                    "The rule reports a run of lines of a plain comment that have the form of code.",
                    "The form alone does not show whether the text is commented-out code, a formula, a diagram or a list of values.",
                    "If `[doc-formats]` names the format of a doc comment, that format determines what is code, and the rule skips the comment.",
                ],
                reason: &[
                    "No rule of prose reads such a line, so prose in it escapes every rule of prose.",
                    "Commented-out code also becomes outdated, and the history of git retains it.",
                ],
                resolution: &[
                    "- Delete commented-out code.",
                    "- Put an example, a formula or a diagram in a fence.",
                    "- Put a command after a `$ ` or `>>>` prompt.",
                    "- State the meaning of a name or a value in a sentence.",
                    "- Put code that must stay between `tersely-off[code-like-comment]: <why it stays>` and `tersely-on`.",
                    "- Put prose between `tersely-not[code-like-comment]: <why it is prose>` and `tersely-on`, and every rule reads it.",
                ],
            },
        }
    }

    fn check(&self, ctx: &CheckContext<'_>, findings: &mut Vec<Finding>) {
        let message = "text in the form of code, which no rule of prose reads: delete it if it is commented-out code, put an example, a formula or a diagram in a fence, put a command after `$ `, or state the meaning of a name or a value in a sentence; if the text is prose, put it between `tersely-not[code-like-comment]: <why it is prose>` and `tersely-on`";
        report_skip_runs(self, ctx, findings, Skip::CodeLike, message);
    }
}
