// SPDX-License-Identifier: MIT
//! This module implements the `ascii` rule, which rejects characters outside ASCII in prose.

use std::sync::LazyLock;

use regex::Regex;

use crate::outcome::diagnostic::{Explanation, Finding, RuleDoc, RuleScope};
use crate::parse::{CodeMark, Unit, UnitBytes};
use crate::rules::report::push_unit_finding;
use crate::rules::{CheckContext, Rule};
use crate::text::position::ByteOffset;

/// Unless the prose uses ASCII HTML character references for them, this rule reports non-ASCII characters.
pub(crate) struct Ascii;

static NON_ASCII_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"[^\x00-\x7f]+"));

fn is_written_in_ascii(unit: &Unit, at: ByteOffset<UnitBytes>) -> bool {
    let Some(place) = unit.places().get(at.get()).copied().flatten() else {
        return false;
    };
    let Some(raw) = unit.raw_lines.get(&place.line) else {
        return false;
    };
    if place.offset < raw.start {
        return false;
    }
    let offset = place.offset - raw.start;
    raw.text.get(offset..).and_then(|rest| rest.chars().next()).is_some_and(|ch| ch.is_ascii())
}

impl Rule for Ascii {
    fn id(&self) -> &'static str {
        "ascii"
    }

    fn description(&self) -> &'static str {
        "A character outside ASCII that is not in code."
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
            bad_example: "# The café is open.\n".to_string(),
            good_example: "# The name `café` has an accent.\n".to_string(),
            explanation: Explanation {
                coverage: &[
                    "The rule reports a character outside ASCII in prose, such as a curly quotation mark or an arrow.",
                    "A character in code is no finding, and neither is a character reference such as `&eacute;`, because the source writes it in ASCII.",
                ],
                reason: &[
                    "Not every tool reads a source file as UTF-8.",
                    "For example, the compiler of Microsoft reads a file without a byte-order mark in the code page of the system, unless it receives `/utf-8`.",
                ],
                resolution: &[
                    "- Write the character in ASCII, such as `->` for an arrow.",
                    "- Write its name or its meaning in words.",
                    "- If the text is about the character, mark the character as code.",
                ],
            },
        }
    }

    fn check(&self, ctx: &CheckContext<'_>, findings: &mut Vec<Finding>) {
        for unit in &ctx.prose.units {
            if unit.text.is_ascii() {
                continue;
            }
            for matched in NON_ASCII_RE.find_iter(&unit.text) {
                let at = ByteOffset::new(matched.start());
                if !is_written_in_ascii(unit, at) {
                    let notation = unit.code_mark_at(at).and_then(CodeMark::text_notation);
                    let code_remedy = notation.map_or(String::new(), |notation| {
                        format!(", or mark it as code with {notation} if the text is about it")
                    });
                    let message = format!("a character outside ASCII: write it in ASCII or in words{code_remedy}");
                    push_unit_finding(self, ctx, findings, unit, at, message);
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
    use crate::parse::{Place, ProseMap, RawLine, Scope, Span, Unit, places_on_line};
    use crate::rules::{CommentContext, Input, InputKind, RuleOptions, active_rules, run_rules};
    use crate::text::position::{ByteInLine, LineNumber};

    #[test]
    fn written_in_ascii_accepts_html_character_reference() {
        let text = "Alpha \u{2003} beta.";
        let columns = [0, 1, 2, 3, 4, 5, 6, 12, 13, 14, 15, 16, 17];
        let places =
            text.chars().zip(columns).flat_map(|(ch, col)| vec![Some(Place::on(1, col)); ch.len_utf8()]).collect();
        let mut unit = Unit::new(Scope::Paragraph, text.to_string(), places, vec![Span::from_bytes(0, text.len())]);
        Arc::make_mut(&mut unit.raw_lines)
            .insert(LineNumber::FIRST, RawLine { text: "Alpha &emsp; beta.".to_string(), start: ByteInLine::ZERO });
        assert!(is_written_in_ascii(&unit, ByteOffset::new(6)));
    }

    #[test]
    fn ascii_and_modals_map_unicode_char_columns_correctly() {
        let text = "Café should pass; café.";
        let places = places_on_line(LineNumber::FIRST, text, ByteInLine::new(2));
        let mut unit = Unit::new(Scope::Paragraph, text.to_string(), places, vec![Span::from_bytes(0, text.len())]);
        Arc::make_mut(&mut unit.raw_lines)
            .insert(LineNumber::FIRST, RawLine { text: text.to_string(), start: ByteInLine::new(2) });
        let view = ProseMap { units: vec![unit], ..ProseMap::default() };
        let lines = vec![format!("# {text}")];
        let comments = BTreeMap::new();
        let directives = BTreeSet::new();
        let skips = BTreeMap::new();
        let ctx = CheckContext {
            measured_lines: &lines,
            prose: &view,
            options: RuleOptions::default(),
            input: Input::Code(CommentContext {
                comment_lines: &comments,
                annotations: &[],
                directive_lines: &directives,
                skips: &skips,
                reader_findings: &[],
                language: None,
                tool_directive_lines: &BTreeSet::new(),
                exceptions: &BTreeMap::new(),
                unreasoned_lint_attributes: &[],
                comment_shapes: &[],
            }),
        };
        let enabled = active_rules(|id| matches!(id, "modals" | "semicolon" | "ascii"), InputKind::Code);
        let mut findings = run_rules(&ctx, &enabled);
        findings.sort_by_key(|finding| finding.column);
        let by_rule: Vec<(&str, usize)> =
            findings.iter().map(|finding| (finding.rule_id, finding.column.get())).collect();
        assert_eq!(by_rule, vec![("ascii", 6), ("modals", 8), ("semicolon", 19), ("ascii", 24)]);
    }
}
