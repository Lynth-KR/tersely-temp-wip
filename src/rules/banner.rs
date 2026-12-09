// SPDX-License-Identifier: MIT
//! This module implements the `Banner` rule, which flags decorative comment dividers.

use crate::diagnostic::{Finding, ProseNeed, RuleDoc, RuleScope};
use crate::extract::comments::classify::NotProseReason;
use crate::rules::helpers::report_reason;
use crate::rules::{CheckContext, Rule};

/// This rule reports decorative banner lines in code comments.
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
        let message =
            "a banner comment: delete the decoration, and keep a title only as a full sentence about the code below";
        report_reason(self, ctx, out, NotProseReason::Banner, message);
    }
}
