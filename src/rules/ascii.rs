// SPDX-License-Identifier: MIT
//! This module implements the `Ascii` rule, which rejects non-ASCII prose characters outside backticks.

use std::sync::LazyLock;

use regex::Regex;

use crate::diagnostic::{Finding, ProseNeed, RuleDoc, RuleScope};
use crate::extract::document::Unit;
use crate::rules::helpers::push_unit_finding;
use crate::rules::{CheckContext, Rule};

/// This rule reports non-ASCII characters in prose unless written via ASCII HTML entity references.
pub(crate) struct Ascii;

static NON_ASCII_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"[^\x00-\x7f]+"));

fn written_in_ascii(unit: &Unit, at: usize) -> bool {
    let Some(place) = unit.places().get(at).copied().flatten() else {
        return false;
    };
    let Some(raw) = unit.raw.get(&place.line()) else {
        return false;
    };
    if place.offset() < raw.first_offset {
        return false;
    }
    let offset = place.offset() - raw.first_offset;
    raw.text.get(offset..).and_then(|rest| rest.chars().next()).is_some_and(|ch| ch.is_ascii())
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
            for m in NON_ASCII_RE.find_iter(&unit.text) {
                if !written_in_ascii(unit, m.start()) {
                    push_unit_finding(ctx, out, unit, m.start(), self, message.to_string());
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};
    use std::sync::Arc;

    use super::*;
    use crate::extract::comments::classify::Classified;
    use crate::extract::document::{Place, RawLine, Scope, Span, Unit, View, places_of};
    use crate::rules::{CommentContext, Input, RuleOptions, active_rules, run_rules};

    #[test]
    fn written_in_ascii_accepts_html_character_reference() {
        let text = "Alpha \u{2003} beta.";
        let columns = [0, 1, 2, 3, 4, 5, 6, 12, 13, 14, 15, 16, 17];
        let places =
            text.chars().zip(columns).flat_map(|(ch, col)| vec![Some(Place::on(1, col)); ch.len_utf8()]).collect();
        let mut unit = Unit::new(Scope::Paragraph, text.to_string(), places, vec![Span::new(0, text.len())]);
        Arc::make_mut(&mut unit.raw).insert(1, RawLine { text: "Alpha &emsp; beta.".to_string(), first_offset: 0 });
        assert!(written_in_ascii(&unit, 6));
    }

    #[test]
    fn ascii_and_modals_map_unicode_char_columns_correctly() {
        let text = "Café should pass; café.";
        let places = places_of(text, 2).into_iter().map(|column| column.map(|column| Place::on(1, column))).collect();
        let mut unit = Unit::new(Scope::Paragraph, text.to_string(), places, vec![Span::new(0, text.len())]);
        Arc::make_mut(&mut unit.raw).insert(1, RawLine { text: text.to_string(), first_offset: 2 });
        let view = View { units: vec![unit], ..View::default() };
        let lines = vec![format!("# {text}")];
        let comments = BTreeMap::new();
        let directives = BTreeSet::new();
        let classified = Classified::default();
        let ctx = CheckContext {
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
        let by_rule: Vec<(&str, usize)> = found.iter().map(|f| (f.rule, f.column)).collect();
        assert_eq!(by_rule, vec![("Ascii", 6), ("Modals", 8), ("Semicolon", 19), ("Ascii", 24)]);
    }
}
