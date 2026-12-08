// SPDX-License-Identifier: MIT
//! Implements the `Ascii` rule rejecting non-ASCII prose characters outside backticks.

use std::sync::OnceLock;

use regex::Regex;

use crate::diagnostic::{Finding, ProseNeed, RuleDoc, RuleScope};
use crate::document::{Unit, byte_chars};
use crate::rules::helpers::push_unit_finding;
use crate::rules::{CheckContext, Rule};

/// Reports non-ASCII characters in prose unless written via ASCII HTML entity references.
pub(crate) struct Ascii;

fn non_ascii_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"[^\x00-\x7f]+"))
}

fn written_in_ascii(unit: &Unit, char_index: usize) -> bool {
    let Some(place) = unit.places.get(char_index).copied().flatten() else {
        return false;
    };
    let Some((text, first)) = unit.raw.get(&place.0) else {
        return false;
    };
    if place.1 < *first {
        return false;
    }
    let offset = place.1 - *first;
    text.chars().nth(offset).is_some_and(|ch| ch.is_ascii())
}

impl Rule for Ascii {
    fn id(&self) -> &'static str {
        "Ascii"
    }

    fn description(&self) -> &'static str {
        "A character outside ASCII that is not in backticks."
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
            bad: "# The café is open.\n".to_string(),
            good: "# The name `café` has an accent.\n".to_string(),
            remedy: "Write the text in ASCII, or put the text about a character in backticks.",
        }
    }

    fn check(&self, ctx: &CheckContext<'_>, out: &mut Vec<Finding>) {
        let message =
            "a character outside ASCII: write it in ASCII or in words, or in backticks if the text is about it";
        for unit in &ctx.view.units {
            if unit.text.is_ascii() {
                continue;
            }
            let bc = byte_chars(&unit.text);
            for m in non_ascii_re().find_iter(&unit.text) {
                let char_idx = bc[m.start()];
                if !written_in_ascii(unit, char_idx) {
                    push_unit_finding(out, unit, char_idx, self, message.to_string());
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, HashSet};
    use std::sync::Arc;

    use super::*;
    use crate::comments::classify::Classified;
    use crate::document::{Unit, View};
    use crate::rules::{CommentContext, Input, RuleOptions, active_rules, run_rules};

    #[test]
    fn written_in_ascii_accepts_html_character_reference() {
        let text = "Alpha \u{2003} beta.";
        let char_count = text.chars().count();
        let mut unit = Unit::new(
            "text".to_string(),
            text.to_string(),
            vec![
                Some((1, 0)),
                Some((1, 1)),
                Some((1, 2)),
                Some((1, 3)),
                Some((1, 4)),
                Some((1, 5)),
                Some((1, 6)),
                Some((1, 12)),
                Some((1, 13)),
                Some((1, 14)),
                Some((1, 15)),
                Some((1, 16)),
                Some((1, 17)),
            ],
            vec![(0, char_count)],
        );
        Arc::make_mut(&mut unit.raw).insert(1, ("Alpha &emsp; beta.".to_string(), 0));
        assert!(written_in_ascii(&unit, 6));
    }

    #[test]
    fn ascii_and_modals_map_unicode_char_columns_correctly() {
        let text = "Café should pass; café.";
        let char_count = text.chars().count();
        let mut unit = Unit::new(
            "text".to_string(),
            text.to_string(),
            (0..char_count).map(|c| Some((1, c + 2))).collect(),
            vec![(0, char_count)],
        );
        Arc::make_mut(&mut unit.raw).insert(1, (text.to_string(), 2));
        let view = View { units: vec![unit], ..View::default() };
        let lines = vec![format!("# {text}")];
        let comments = BTreeMap::new();
        let directives = HashSet::new();
        let classified = Classified::default();
        let ctx = CheckContext {
            kind: "a.py",
            lines: &lines,
            view: &view,
            options: RuleOptions::default(),
            input: Input::Code(CommentContext {
                comments: &comments,
                directives: &directives,
                classified: &classified,
                language: None,
            }),
        };
        let enabled = active_rules(|id| matches!(id, "Modals" | "Semicolon" | "Ascii"), false);
        let mut found = run_rules(&ctx, &enabled);
        found.sort_by_key(|f| f.column);
        let by_rule: Vec<(&str, usize)> = found.iter().map(|f| (f.rule.as_str(), f.column)).collect();
        assert_eq!(by_rule, vec![("Ascii", 6), ("Modals", 8), ("Semicolon", 19), ("Ascii", 24)]);
    }
}
