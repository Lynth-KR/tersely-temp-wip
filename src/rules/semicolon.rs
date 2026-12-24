// SPDX-License-Identifier: MIT
//! This module implements the `semicolon` rule, which requires two full sentences instead of a semicolon.

use crate::outcome::diagnostic::{Explanation, Finding, RuleDoc, RuleScope};
use crate::rules::report::push_unit_finding;
use crate::rules::{CheckContext, Rule};
use crate::text::position::ByteOffset;

/// This rule reports semicolons in prose units.
pub(crate) struct Semicolon;

impl Rule for Semicolon {
    fn id(&self) -> &'static str {
        "semicolon"
    }

    fn description(&self) -> &'static str {
        "A semicolon."
    }

    fn scope(&self) -> RuleScope {
        RuleScope::Prose
    }

    fn applies_to_commit_msg(&self) -> bool {
        true
    }

    fn doc(&self) -> RuleDoc {
        RuleDoc {
            file_name: "a.py",
            bad_example: "# Read the file; then parse it.\n".to_string(),
            good_example: "# Read the file.\n# Then parse it.\n".to_string(),
            explanation: Explanation {
                coverage: &["The rule reports a semicolon in prose.", "A semicolon in code is no finding."],
                reason: &[
                    "Tersely asks for one fact in each sentence, and a semicolon joins two sentences.",
                    "ASD-STE100 (Simplified Technical English), Issue 9, excludes the semicolon too (rule 8.1).",
                ],
                resolution: &[
                    "- Write two full sentences.",
                    "- If semicolons separate the items of a list, write a list with one item on each line.",
                ],
            },
        }
    }

    fn check(&self, ctx: &CheckContext<'_>, findings: &mut Vec<Finding>) {
        for unit in &ctx.prose.units {
            for (at, _) in unit.text.match_indices(';') {
                push_unit_finding(
                    self,
                    ctx,
                    findings,
                    unit,
                    ByteOffset::new(at),
                    "a semicolon: write two full sentences".to_string(),
                );
            }
        }
    }
}
