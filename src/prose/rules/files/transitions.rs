// SPDX-License-Identifier: MIT

use super::super::phrases::{Boundary, Entry, PhraseSpec, Phrases};
use super::super::rule::{Examples, Meta, Reads, Rule};
use crate::diagnostic::Severity;

pub(super) static TRANSITIONS: Rule = Rule {
    meta: Meta {
        name: "Transitions",
        reports_as: None,
        description: "A stock connective, such as Moreover.",
        notes: &[
            "Formal connectives that generated prose uses at every paragraph boundary.",
            "One of them is fine, but they cluster.",
        ],
        message: "Stock connective: '%s'. Cut it. If the sentences have a relation, such as a cause, name it with because or so.",
        level: Severity::Suggestion,
        reads: Reads::Default,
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
