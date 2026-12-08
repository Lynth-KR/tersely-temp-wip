// SPDX-License-Identifier: MIT
//! Implements the `Fragment` rule catching short leading or pre-colon phrases.

use std::sync::OnceLock;

use regex::Regex;

use crate::diagnostic::{Finding, ProseNeed, RuleDoc, RuleScope, Severity};
use crate::document::sentence_words;
use crate::rules::{CheckContext, Rule, make_finding};

const OPENING_MARKS: &[char] = &['[', '"', '\'', '*', '_', '<'];

/// Suggests expanding short parenthetical, conjunction-led, or pre-colon fragments.
pub(crate) struct Fragment;

fn conjunction_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"\A(?:And|Or|But|Nor|Yet)\b"))
}

fn colon_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r":\s+"))
}

fn fragments(text: &str, limit: usize) -> Vec<&'static str> {
    let mut found = Vec::new();
    let opener = text.trim_start_matches(OPENING_MARKS);
    if (opener.starts_with('(') || conjunction_re().is_match(opener)) && sentence_words(text) <= limit {
        found.push("a short sentence opens with a parenthesis or a conjunction: join it to the sentence before it");
    }
    if let Some(colon) = colon_re().find(text)
        && sentence_words(&text[..colon.start()]) <= limit
    {
        found.push(
            "the text before the colon is a short phrase: write a full sentence, or drop a label such as `Note:`",
        );
    }
    found
}

impl Rule for Fragment {
    fn id(&self) -> &'static str {
        "Fragment"
    }

    fn description(&self) -> &'static str {
        "A short phrase that is not a sentence, next to a colon or after a parenthesis or conjunction."
    }

    fn default_severity(&self) -> Severity {
        Severity::Suggestion
    }

    fn scope(&self) -> RuleScope {
        RuleScope::Prose
    }

    fn prose_need(&self) -> ProseNeed {
        ProseNeed::Always
    }

    fn doc(&self) -> RuleDoc {
        RuleDoc {
            name: "a.py",
            bad: "x = 1\n# No message: the runner reports it.\n".to_string(),
            good: "x = 1\n# The test prints no message, because the runner reports the failure.\n".to_string(),
            remedy: "Write a full sentence in place of the phrase.",
        }
    }

    fn check(&self, ctx: &CheckContext<'_>, out: &mut Vec<Finding>) {
        let limit = ctx.options.fragment_words;
        for unit in &ctx.view.units {
            if !unit.holds_sentences() || unit.line_numbers().is_empty() {
                continue;
            }
            for &(start, end) in &unit.sentences {
                let (line, column) = unit.place(start);
                let text = unit.slice_chars(start, end);
                for message in fragments(text, limit) {
                    out.push(make_finding(line, self.id(), message, None, column));
                }
            }
        }
    }
}
