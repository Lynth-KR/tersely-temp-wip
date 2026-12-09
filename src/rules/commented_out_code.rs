// SPDX-License-Identifier: MIT
//! This module implements the `CommentedOutCode` rule, which rejects commented-out source code.

use crate::diagnostic::{Finding, ProseNeed, RuleDoc, RuleScope};
use crate::extract::comments::classify::NotProseReason;
use crate::rules::helpers::report_reason;
use crate::rules::{CheckContext, Rule};

/// This rule reports comment lines classified as commented-out code.
pub(crate) struct CommentedOutCode;

impl Rule for CommentedOutCode {
    fn id(&self) -> &'static str {
        "CommentedOutCode"
    }

    fn description(&self) -> &'static str {
        "A comment that looks like commented-out code."
    }

    fn scope(&self) -> RuleScope {
        RuleScope::CommentsOnly
    }

    fn prose_need(&self) -> ProseNeed {
        ProseNeed::Never
    }

    fn doc(&self) -> RuleDoc {
        RuleDoc {
            name: "a.py",
            bad: "# fn main() {\n".to_string(),
            good: "x = 1\n".to_string(),
            remedy: "Delete the code. The history of git keeps it.",
        }
    }

    fn check(&self, ctx: &CheckContext<'_>, out: &mut Vec<Finding>) {
        let message = "a comment that looks like commented-out code: delete it, or put an example of code in backticks";
        report_reason(self, ctx, out, NotProseReason::CommentedCode, message);
    }
}
