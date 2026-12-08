// SPDX-License-Identifier: MIT
//! Implements the `CommentedOutCode` rule rejecting commented-out source code.

use crate::comments::classify::NotProseReason;
use crate::diagnostic::{Finding, ProseNeed, RuleDoc, RuleScope};
use crate::rules::{CheckContext, Rule, make_finding};

/// Reports comment lines classified as commented-out code.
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
        let Some(cc) = &ctx.comments else {
            return;
        };
        let message = "a comment that looks like commented-out code: delete it, or put an example of code in backticks";
        for (&number, &reason) in &cc.classified.not_prose {
            if reason == NotProseReason::CommentedCode {
                out.push(make_finding(number, self.id(), message, None, 1));
            }
        }
    }
}
