// SPDX-License-Identifier: MIT
//! Implements the `Semicolon` rule asking for two full sentences instead of a semicolon.

use crate::diagnostic::{Finding, ProseNeed, RuleDoc, RuleScope};
use crate::document::byte_chars;
use crate::rules::helpers::{char_index_at, push_unit_finding};
use crate::rules::{CheckContext, Rule};

/// Reports semicolons in prose units.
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
            let map = if unit.text.is_ascii() { None } else { Some(byte_chars(&unit.text)) };
            for (byte_idx, _) in unit.text.match_indices(';') {
                let char_idx = char_index_at(byte_idx, map.as_deref());
                push_unit_finding(out, unit, char_idx, self.id(), "a semicolon: write two full sentences".to_string());
            }
        }
    }
}
