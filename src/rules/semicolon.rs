// SPDX-License-Identifier: MIT
//! This module implements the `Semicolon` rule, which asks for two full sentences instead of a semicolon.

use crate::diagnostic::{Finding, ProseNeed, RuleDoc, RuleScope};
use crate::rules::helpers::push_unit_finding;
use crate::rules::{CheckContext, Rule};

/// This rule reports semicolons in prose units.
pub(crate) struct Semicolon;

impl Rule for Semicolon {
    fn id(&self) -> &'static str {
        "Semicolon"
    }

    fn description(&self) -> &'static str {
        "A semicolon."
    }

    fn scope(&self) -> RuleScope {
        RuleScope::Prose
    }

    fn prose_need(&self) -> ProseNeed {
        ProseNeed::Always
    }

    fn applies_to_commit_msg(&self) -> bool {
        true
    }

    fn doc(&self) -> RuleDoc {
        RuleDoc {
            name: "a.py",
            bad: "# Read the file; then parse it.\n".to_string(),
            good: "# Read the file.\n# Then parse it.\n".to_string(),
            remedy: "Write two sentences.",
        }
    }

    fn check(&self, ctx: &CheckContext<'_>, out: &mut Vec<Finding>) {
        for unit in &ctx.view.units {
            for (at, _) in unit.text.match_indices(';') {
                push_unit_finding(ctx, out, unit, at, self, "a semicolon: write two full sentences".to_string());
            }
        }
    }
}
