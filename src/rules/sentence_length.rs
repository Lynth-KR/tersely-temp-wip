// SPDX-License-Identifier: MIT
//! This module implements the `sentence-length` rule, which caps prose sentences at 25 words.

use crate::outcome::diagnostic::{Explanation, Finding, RuleDoc, RuleScope};
use crate::rules::{CheckContext, Rule};
use crate::text::words::word_count;

const MAX_WORDS: usize = 25;

/// This rule reports prose sentences exceeding 25 words.
pub(crate) struct SentenceLength;

impl Rule for SentenceLength {
    fn id(&self) -> &'static str {
        "sentence-length"
    }

    fn description(&self) -> &'static str {
        "A sentence of more than 25 words."
    }

    fn scope(&self) -> RuleScope {
        RuleScope::Prose
    }

    fn applies_to_commit_msg(&self) -> bool {
        true
    }

    fn doc(&self) -> RuleDoc {
        let long_words = ["word"; 26].join(" ");
        RuleDoc {
            file_name: "a.py",
            bad_example: format!("# {long_words}.\n"),
            good_example: "# The parser reads the header.\n# Then it reads each table.\n".to_string(),
            explanation: Explanation {
                coverage: &[
                    "The rule reports a sentence of more than 25 words.",
                    "It reads a paragraph, a list item and a block quote, and not a heading.",
                ],
                reason: &[
                    "A long sentence usually states several facts, and a reader must remember all of them until its end.",
                    "ASD-STE100 (Simplified Technical English) has the same limit for descriptive text.",
                ],
                resolution: &[
                    "- Split the sentence into full sentences, each with a verb and one fact.",
                    "- Delete the words that add nothing.",
                ],
            },
        }
    }

    fn check(&self, ctx: &CheckContext<'_>, findings: &mut Vec<Finding>) {
        for unit in &ctx.prose.units {
            if !unit.has_sentence_scope() {
                continue;
            }
            for &span in &unit.sentences {
                let text = &unit.text[span.byte_range()];
                let sentence_words = word_count(text);
                if sentence_words > MAX_WORDS
                    && let Some(place) = unit.place(span.start)
                {
                    let message = format!(
                        "a sentence of {sentence_words} words, more than {MAX_WORDS}: split it into full sentences, each with a verb, or cut the words that add nothing"
                    );
                    findings.push(self.finding_at(ctx, place, message));
                }
            }
        }
    }
}
