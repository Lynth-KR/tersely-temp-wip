// SPDX-License-Identifier: MIT

use super::super::phrases::{Boundary, PhraseSpec, Phrases};
use super::super::rule::{Examples, Meta, Rule, RuleScope};
use crate::outcome::diagnostic::{Explanation, Severity};

pub(super) static HEDGING: Rule = Rule {
    meta: Meta {
        name: "hedging",
        reports_as: None,
        description: "A hedge, such as `arguably`.",
        explanation: Explanation {
            coverage: &["The rule reports a hedge, such as `arguably`, `generally speaking` or `in most cases`."],
            reason: &["A hedge sounds careful, but it does not say when the claim is true."],
            resolution: &[
                "- If the code shows when the claim is true, state that condition.",
                "- If the claim is always true, delete the hedge.",
                "- Otherwise retain the hedge, because it states how often the claim is true.",
            ],
        },
        message: "Hedge: '%s'. If the code shows when the claim is true, state that condition. If the claim is always true, delete the hedge. Otherwise retain it, because it states how often the claim is true.",
        severity: Severity::Suggestion,
        applies_to: RuleScope::All,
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
