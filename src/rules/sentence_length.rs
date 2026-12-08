// SPDX-License-Identifier: MIT
//! Implements the `SentenceLength` rule capping prose sentences at 25 words.

use crate::diagnostic::{Finding, ProseNeed, RuleDoc, RuleScope};
use crate::document::sentence_words;
use crate::rules::{CheckContext, Rule};

const MAX_WORDS: usize = 25;

/// Reports prose sentences exceeding 25 words.
pub(crate) struct SentenceLength;

impl Rule for SentenceLength {
    fn id(&self) -> &'static str {
        "SentenceLength"
    }

    fn description(&self) -> &'static str {
        "A sentence of more than 25 words."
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
        let long_words = ["word"; 26].join(" ");
        RuleDoc {
            name: "a.py",
            bad: format!("# {long_words}.\n"),
            good: "# The parser reads the header.\n# Then it reads each table.\n".to_string(),
            remedy: "Split the sentence, one fact in each, at most 25 words in each.",
        }
    }

    fn check(&self, ctx: &CheckContext<'_>, out: &mut Vec<Finding>) {
        for unit in &ctx.view.units {
            if !unit.holds_sentences() {
                continue;
            }
            for &(start, end) in &unit.sentences {
                let text = &unit.text[start..end];
                let words = sentence_words(text);
                if words > MAX_WORDS {
                    let (line, offset) = unit.place(start);
                    if line == 0 {
                        continue;
                    }
                    let message = format!(
                        "a sentence of {words} words, more than {MAX_WORDS}: split it into full sentences, each with a verb, or cut the words that add nothing"
                    );
                    out.push(self.finding(line, ctx.column(line, offset), message));
                }
            }
        }
    }
}
