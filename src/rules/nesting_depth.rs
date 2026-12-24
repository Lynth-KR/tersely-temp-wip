// SPDX-License-Identifier: MIT
//! This module implements the `nesting-depth` rule.
//! It reports a text that nests more than 100 levels.

use crate::outcome::diagnostic::{Explanation, Finding, RuleDoc, RuleScope};
use crate::rules::{CheckContext, Rule};

/// This rule reports a text that nests past the limit of the readers.
/// Each reader counts the levels of its own grammar, so the rule reports what the parse layer produced.
pub(crate) struct NestingDepth;

impl Rule for NestingDepth {
    fn id(&self) -> &'static str {
        "nesting-depth"
    }

    fn description(&self) -> &'static str {
        "A text that nests more than 100 levels, from which Tersely reads no prose."
    }

    fn scope(&self) -> RuleScope {
        RuleScope::Prose
    }

    fn applies_to_commit_msg(&self) -> bool {
        true
    }

    fn doc(&self) -> RuleDoc {
        RuleDoc {
            file_name: "a.md",
            bad_example: format!("{} The door opens.\n", ">".repeat(101)),
            good_example: "> The door opens.\n".to_string(),
            explanation: Explanation {
                coverage: &[
                    "The rule reports a comment, a document, a commit message or the reason of a directive that nests more than 100 levels.",
                    "A level is a list, a block quote, or an HTML `blockquote`, `ul`, `ol` or `dl`.",
                    "In some formats, a tag or a directive that contains text is a level too.",
                    "The finding is at the opener of level 101.",
                ],
                reason: &[
                    "The limit prevents an input from exhausting the stack or the time of the check.",
                    "Tersely reads no prose from such a text, so no rule of prose checks it.",
                    "In a plain comment, only the run of lines that nests too deep remains unread.",
                ],
                resolution: &["Flatten the text, so that at most 100 levels nest."],
            },
        }
    }

    fn check(&self, ctx: &CheckContext<'_>, findings: &mut Vec<Finding>) {
        findings.extend(ctx.reader_findings().iter().filter(|finding| finding.rule_id == self.id()).cloned());
    }
}
