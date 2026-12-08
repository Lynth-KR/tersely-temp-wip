// SPDX-License-Identifier: MIT
//! Implements the `British` rule asking for American English spellings outside identifiers.

use std::sync::OnceLock;

use regex::Regex;

use crate::diagnostic::{Finding, ProseNeed, RuleDoc, RuleScope};
use crate::document::byte_chars;
use crate::rules::helpers::{char_index_at, push_unit_finding};
use crate::rules::{CheckContext, Rule};

/// Reports British English spellings in prose outside identifier tokens.
pub(crate) struct British;

fn british_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        crate::compile_regex(
            r"(?i)\b(\w*(colour|flavour|behaviour|favour|honour|labour|neighbour|harbour)\w*|centres?|fibres?|metres?|litres?|licences?|analys(e|ed|es|ing)|catalogues?|greys?|artefacts?|model(led|ling)|label(led|ling)|travel(led|ling)|cancel(led|ling)|programmes?|(initiali|normali|seriali|deseriali|optimi|organi|recogni|reali|minimi|maximi|utili|summari|customi|prioriti|visuali|synchroni|categori|emphasi|standardi|tokeni|parameteri)s(e|ed|es|ing|ation|ations|er|ers))\b",
        )
    })
}

fn identifier_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"\A\w*(?:_|[a-z][A-Z])\w*\z"))
}

impl Rule for British {
    fn id(&self) -> &'static str {
        "British"
    }

    fn description(&self) -> &'static str {
        "A British spelling outside an identifier."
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
            bad: "# Normalise the colour.\n".to_string(),
            good: "# Normalize the color.\n".to_string(),
            remedy: "Use the American spelling.",
        }
    }

    fn check(&self, ctx: &CheckContext<'_>, out: &mut Vec<Finding>) {
        for unit in &ctx.view.units {
            let map = if unit.text.is_ascii() { None } else { Some(byte_chars(&unit.text)) };
            for m in british_re().find_iter(&unit.text) {
                let word = m.as_str();
                if !identifier_re().is_match(word) {
                    let char_idx = char_index_at(m.start(), map.as_deref());
                    push_unit_finding(
                        out,
                        unit,
                        char_idx,
                        self.id(),
                        format!("the British spelling \"{word}\": use the American spelling"),
                    );
                }
            }
        }
    }
}
