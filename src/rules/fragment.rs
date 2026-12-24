// SPDX-License-Identifier: MIT
//! This module implements the `fragment` rule, which reports short leading or pre-colon phrases.

use std::sync::LazyLock;

use regex::Regex;

use crate::outcome::diagnostic::{Explanation, Finding, RuleDoc, RuleScope, Severity};
use crate::rules::report::sentence_units;
use crate::rules::{CheckContext, Rule};
use crate::text::words::word_count;

const OPENING_MARKS: &[char] = &['[', '"', '\'', '*', '_', '<'];

/// This rule suggests expanding short parenthetical, conjunction-led, or pre-colon fragments.
pub(crate) struct Fragment;

static CONJUNCTION_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"\A(?:And|Or|But|Nor|Yet)\b"));

static COLON_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r":\s+"));

fn fragment_messages(text: &str, limit: usize) -> Vec<&'static str> {
    let mut messages = Vec::new();
    let trimmed_text = text.trim_start_matches(OPENING_MARKS);
    if (trimmed_text.starts_with('(') || CONJUNCTION_RE.is_match(trimmed_text)) && word_count(text) <= limit {
        messages.push("a short sentence opens with a parenthesis or a conjunction: join it to the sentence before it");
    }
    if let Some(colon) = COLON_RE.find(text)
        && word_count(&text[..colon.start()]) <= limit
    {
        messages.push(
            "the text before the colon is a short phrase: write a full sentence, or drop a label such as `Note:`",
        );
    }
    messages
}

impl Rule for Fragment {
    fn id(&self) -> &'static str {
        "fragment"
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

    fn doc(&self) -> RuleDoc {
        RuleDoc {
            file_name: "a.py",
            bad_example: "x = 1\n# No message: the runner reports it.\n".to_string(),
            good_example: "x = 1\n# The test prints no message, because the runner reports the failure.\n".to_string(),
            explanation: Explanation {
                coverage: &[
                    "The rule reports a short phrase before a colon, if text follows the colon in the same paragraph.",
                    "So a phrase that introduces a list, such as `The arms:`, is no finding.",
                    "The setting `fragment-words` is the largest number of words of such a phrase, 3 by default.",
                    "The rule also reports a sentence of so few words that opens with a parenthesis or with `And`, `Or`, `But`, `Nor` or `Yet`.",
                    "The first sentence of a doc comment or of a file header is no exception.",
                ],
                reason: &["A phrase states no claim that a reader can check against the code."],
                resolution: &[
                    "- Write the full sentence that the phrase means.",
                    "- Delete a label such as `Note:`.",
                    "- Join a short sentence to the sentence before it.",
                ],
            },
        }
    }

    fn check(&self, ctx: &CheckContext<'_>, findings: &mut Vec<Finding>) {
        let limit = ctx.options.fragment_words;
        for (_, unit) in sentence_units(ctx.prose) {
            for &span in &unit.sentences {
                let Some(place) = unit.place(span.start) else {
                    continue;
                };
                let text = &unit.text[span.byte_range()];
                for message in fragment_messages(text, limit) {
                    findings.push(self.finding_at(ctx, place, message));
                }
            }
        }
    }
}
