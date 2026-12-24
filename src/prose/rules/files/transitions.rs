// SPDX-License-Identifier: MIT

use super::super::phrases::{Boundary, Entry, PhraseSpec, Phrases};
use super::super::rule::{Examples, Meta, Rule, RuleScope};
use crate::outcome::diagnostic::{Explanation, Severity};

pub(super) static TRANSITIONS: Rule = Rule {
    meta: Meta {
        name: "transitions",
        reports_as: None,
        description: "A stock connective, such as `Moreover`.",
        explanation: Explanation {
            coverage: &[
                "The rule reports a stock connective at the start of a sentence, such as `Moreover,`, `Ultimately,` or `That said,`.",
            ],
            reason: &[
                "Generated text uses such connectives at almost every paragraph boundary.",
                "One of them is normal, but many of them in one text are a sign of generated text.",
            ],
            resolution: &[
                "- If the sentences have a relation, such as a cause or a contrast, join them with `because`, `so` or `but`.",
                "- Otherwise delete the connective.",
            ],
        },
        message: "Stock connective: '%s'. If the sentences have a relation, such as a cause or a contrast, join them with because, so or but. Otherwise delete the connective.",
        severity: Severity::Suggestion,
        applies_to: RuleScope::All,
        examples: Examples {
            positive: &["Moreover, the cache persists across runs.", "That said, the parser rejects empty input."],
            negative: &["The cache persists across runs.", "The parser rejects empty input."],
        },
    },
    matcher: &MATCHER,
};

static MATCHER: Phrases = Phrases::new(PhraseSpec {
    boundary: Boundary::Ascii,
    plain: &[],
    entries: &[
        Entry::new("(moreover|furthermore|additionally|notably|importantly|consequently|nevertheless|nonetheless),")
            .at_sentence_start(),
        Entry::new("at its core,").at_sentence_start(),
        Entry::new("ultimately,").at_sentence_start(),
        Entry::new("that said,").at_sentence_start(),
        Entry::new("with that in mind,").at_sentence_start(),
    ],
});
