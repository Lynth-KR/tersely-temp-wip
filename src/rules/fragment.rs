// SPDX-License-Identifier: MIT
//! This module implements the `Fragment` rule, which catches short leading or pre-colon phrases.

use std::sync::LazyLock;

use regex::Regex;

use crate::diagnostic::{Finding, ProseNeed, RuleDoc, RuleScope, Severity};
use crate::extract::Span;
use crate::rules::helpers::sentence_units;
use crate::rules::{CheckContext, Rule};
use crate::util::sentence_words;

const OPENING_MARKS: &[char] = &['[', '"', '\'', '*', '_', '<'];

/// This rule suggests expanding short parenthetical, conjunction-led, or pre-colon fragments.
pub(crate) struct Fragment;

static CONJUNCTION_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"\A(?:And|Or|But|Nor|Yet)\b"));

static COLON_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r":\s+"));

fn fragments(text: &str, limit: usize) -> Vec<&'static str> {
    let mut found = Vec::new();
    let opener = text.trim_start_matches(OPENING_MARKS);
    if (opener.starts_with('(') || CONJUNCTION_RE.is_match(opener)) && sentence_words(text) <= limit {
        found.push("a short sentence opens with a parenthesis or a conjunction: join it to the sentence before it");
    }
    if let Some(colon) = COLON_RE.find(text)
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
        for (_, unit) in sentence_units(ctx.view) {
            for &Span { start, end } in &unit.sentences {
                let Some(place) = unit.place(start) else {
                    continue;
                };
                let text = &unit.text[start..end];
                for message in fragments(text, limit) {
                    out.push(self.finding(place.line(), ctx.column(place.line(), place.offset()), message));
                }
            }
        }
    }
}
