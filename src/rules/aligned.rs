// SPDX-License-Identifier: MIT
//! This module implements the `Aligned` rule, which catches indented prose tables and commands in comments.

use crate::diagnostic::{Finding, ProseNeed, RuleDoc, RuleScope};
use crate::extract::comments::classify::NotProseReason;
use crate::rules::{CheckContext, Rule};

/// This rule reports contiguous runs of indented non-prose comment lines.
pub(crate) struct Aligned;

impl Rule for Aligned {
    fn id(&self) -> &'static str {
        "Aligned"
    }

    fn description(&self) -> &'static str {
        "Indented comment text that no rule reads, such as a table."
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
            bad: "# The arms:\n#   plain   the maps of the example\n#   flat    one array\nx = 1\n".to_string(),
            good: "# The arms:\n# - `plain` keeps the maps of the example.\n# - `flat` keeps one array.\nx = 1\n"
                .to_string(),
            remedy: "Write the prose as a list of sentences. Keep a real table between an off directive with its reason and on.",
        }
    }

    fn check(&self, ctx: &CheckContext<'_>, out: &mut Vec<Finding>) {
        let Some(cc) = ctx.code() else {
            return;
        };
        let message = "aligned text, which no rule reads: write prose as sentences or as a list without an indent, put code in a fence, or keep a table between `tersely: off[Aligned] <why it must be a table>` and `tersely: on`";
        let mut previous = 0usize;
        for (&number, &reason) in &cc.classified.not_prose {
            if reason != NotProseReason::Aligned || cc.comments.get(&number).is_none_or(|c| c.text.trim().is_empty()) {
                continue;
            }
            if number != previous + 1 {
                out.push(self.finding(number, 1, message));
            }
            previous = number;
        }
    }
}
