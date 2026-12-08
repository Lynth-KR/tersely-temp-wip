// SPDX-License-Identifier: MIT
//! Implements the `Banner` rule flagging decorative comment dividers.

use crate::comments::classify::NotProseReason;
use crate::diagnostic::{Finding, ProseNeed, RuleDoc, RuleScope};
use crate::rules::{CheckContext, Rule, make_finding};

/// Reports decorative banner lines in code comments.
pub(crate) struct Banner;

impl Rule for Banner {
    fn id(&self) -> &'static str {
        "Banner"
    }

    fn description(&self) -> &'static str {
        "A banner comment."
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
            bad: "# =========\n# The parser\n# =========\n".to_string(),
            good: "# The parser reads the header first.\n".to_string(),
            remedy: "Delete the banner. A comment says what the code cannot say.",
        }
    }

    fn check(&self, ctx: &CheckContext<'_>, out: &mut Vec<Finding>) {
        let Some(cc) = &ctx.comments else {
            return;
        };
        let message =
            "a banner comment: delete the decoration, and keep a title only as a full sentence about the code below";
        for (&number, &reason) in &cc.classified.not_prose {
            if reason == NotProseReason::Banner {
                out.push(make_finding(number, self.id(), message, None, 1));
            }
        }
    }
}
