// SPDX-License-Identifier: MIT
//! This module implements the `banner` rule, which flags decorative comment dividers.

use crate::outcome::diagnostic::{Explanation, Finding, RuleDoc, RuleScope};
use crate::parse::Skip;
use crate::rules::report::report_skip_lines;
use crate::rules::{CheckContext, Rule};

/// This rule reports decorative banner lines in code comments.
pub(crate) struct Banner;

impl Rule for Banner {
    fn id(&self) -> &'static str {
        "banner"
    }

    fn description(&self) -> &'static str {
        "A banner comment."
    }

    fn scope(&self) -> RuleScope {
        RuleScope::CommentsOnly
    }

    fn doc(&self) -> RuleDoc {
        RuleDoc {
            file_name: "a.py",
            bad_example: "# =========\n# The parser\n# =========\n".to_string(),
            good_example: "# The parser reads the header first.\n".to_string(),
            explanation: Explanation {
                coverage: &[
                    "The rule reports a line of five or more of one of the characters `=`, `-`, `*`, `#`, `/`, `~`, `_` and `+`.",
                    "It also reports a title between two runs of three or more of one of these characters.",
                    "It does not read a doc comment whose format `[doc-formats]` names.",
                ],
                reason: &["A comment says what the code cannot say, and a decoration says nothing."],
                resolution: &[
                    "- Delete the decoration.",
                    "- Retain a title only as a full sentence about the code below.",
                    "- Put prose between `tersely-not[banner]: <why it is prose>` and `tersely-on`, and every rule reads it.",
                ],
            },
        }
    }

    fn check(&self, ctx: &CheckContext<'_>, findings: &mut Vec<Finding>) {
        let message =
            "a banner comment: delete the decoration, and retain a title only as a full sentence about the code below";
        report_skip_lines(self, ctx, findings, Skip::Banner, message);
    }
}
