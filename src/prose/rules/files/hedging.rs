// SPDX-License-Identifier: MIT

use super::super::phrases::{Boundary, PhraseSpec, Phrases};
use super::super::rule::{Examples, Meta, Reads, Rule};
use crate::diagnostic::Severity;

pub(super) static HEDGING: Rule = Rule {
    meta: Meta {
        name: "Hedging",
        reports_as: None,
        description: "A hedge, such as arguably.",
        notes: &["Hedges that let a sentence assert nothing while sounding careful."],
        message: "Hedge: '%s'. If the code shows when the claim holds, state that condition. If the claim always holds, cut the hedge. Otherwise keep it, because it says how often the claim holds.",
        level: Severity::Suggestion,
        reads: Reads::Default,
        examples: Examples {
            positive: &["Generally speaking, this path is faster.", "Ideally, the buffer stays small."],
            negative: &["This path runs in constant time.", "Keep the buffer under 4 KB."],
        },
    },
    matcher: &MATCHER,
};

static MATCHER: Phrases = Phrases::new(PhraseSpec {
    boundary: Boundary::Ascii,
    plain: &[
        "it could be argued",
        "some (might|would|may) (say|argue)",
        "generally speaking",
        "in many ways",
        "to some extent",
        "more often than not",
        "can be seen as",
        "arguably",
        "in most cases",
        "for the most part",
        "should probably",
        "we (may|might) want to",
        "it might make sense to",
        "consider whether",
        "in theory",
        "ideally,",
    ],
    entries: &[],
});
