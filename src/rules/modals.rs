// SPDX-License-Identifier: MIT
//! Implements the `Modals` rule forbidding weak or ambiguous modal verbs.

use std::sync::OnceLock;

use regex::Regex;

use crate::diagnostic::{Finding, ProseNeed, RuleDoc, RuleScope};
use crate::document::byte_chars;
use crate::rules::helpers::{char_index_at, push_unit_finding};
use crate::rules::{CheckContext, Rule};

/// Rejects modal verbs other than `can`, `will`, or `must`.
pub(crate) struct Modals;

fn modal_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"\b(?:[Ss]hould|[Ww]ould|may|[Mm]ight|[Cc]ould|[Ss]hall)\b"))
}

fn modal_fix(word: &str) -> &'static str {
    match word {
        "should" => {
            "use \"must\" for what a caller or a user has to do, or state the reason that makes an expectation true, and ask for the reason if the code does not show it"
        }
        "would" => {
            "state the claim and its condition without \"would\": \"will\" for a result that follows, or the present or the past tense for a fact, and ask for the condition if the text and the code do not show it"
        }
        "could" | "might" => {
            "use \"can\" for a possibility and keep its condition, or ask for the condition if the code does not show it"
        }
        "may" => "use \"can\" for a possibility or a permission",
        "shall" => "use \"must\" for a requirement, or \"will\" for a fact",
        _ => "",
    }
}

impl Rule for Modals {
    fn id(&self) -> &'static str {
        "Modals"
    }

    fn description(&self) -> &'static str {
        "A modal verb other than can, will or must."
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
            bad: "# The index should never be negative here.\n".to_string(),
            good: "# `parse` rejects a negative index, so the index cannot be negative here.\n".to_string(),
            remedy: "Use can, will or must. A `should` becomes `must` only if it states a requirement. For an expectation or advice, state the fact behind it, with its reason or its condition.",
        }
    }

    fn check(&self, ctx: &CheckContext<'_>, out: &mut Vec<Finding>) {
        for unit in &ctx.view.units {
            let map = if unit.text.is_ascii() { None } else { Some(byte_chars(&unit.text)) };
            for m in modal_re().find_iter(&unit.text) {
                let word = m.as_str();
                let fix = modal_fix(&word.to_lowercase());
                let char_idx = char_index_at(m.start(), map.as_deref());
                push_unit_finding(out, unit, char_idx, self.id(), format!("the modal verb \"{word}\": {fix}"));
            }
        }
    }
}
