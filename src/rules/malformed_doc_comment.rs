// SPDX-License-Identifier: MIT
//! This module implements the `malformed-doc-comment` rule.
//! It reports a doc comment that its doc tool cannot read.

use crate::outcome::diagnostic::{Explanation, Finding, RuleDoc, RuleScope};
use crate::rules::{CheckContext, Rule};

/// This rule reports the faults that the reader of a doc format finds, such as an inline tag that does not close.
/// Only the reader detects such a fault, so the rule reports what the parse layer produced and detects no fault itself.
pub(crate) struct MalformedDocComment;

impl Rule for MalformedDocComment {
    fn id(&self) -> &'static str {
        "malformed-doc-comment"
    }

    fn description(&self) -> &'static str {
        "A doc comment that its doc tool cannot read."
    }

    fn scope(&self) -> RuleScope {
        RuleScope::CommentsOnly
    }

    fn doc(&self) -> RuleDoc {
        RuleDoc {
            file_name: "A.java",
            bad_example: "/** Opens {@code door. */\nclass A {}\n".to_string(),
            good_example: "/** Opens {@code door}. */\nclass A {}\n".to_string(),
            explanation: Explanation {
                coverage: &[
                    "The rule reports a doc comment that breaks the grammar of its format, such as these:",
                    "",
                    "- An inline tag of Javadoc without its closing brace",
                    "- A comment of C# whose XML is not well-formed",
                    "",
                    "It reads the grammar of a doc comment only if `[doc-formats]` names its format, such as `java = \"javadoc\"`.",
                    "The page of each format says where the finding is and how Tersely reads the rest of the comment.",
                ],
                reason: &[
                    "The doc tool rejects such a comment, drops a part of it, or reads its text in another way than the author expects.",
                ],
                resolution: &["Correct the markup as the message says."],
            },
        }
    }

    fn check(&self, ctx: &CheckContext<'_>, findings: &mut Vec<Finding>) {
        findings.extend(ctx.reader_findings().iter().filter(|finding| finding.rule_id == self.id()).cloned());
    }
}
