// SPDX-License-Identifier: MIT

use super::super::phrases::{Boundary, Entry, PhraseSpec, Phrases};
use super::super::rule::{Examples, Meta, Rule, RuleScope};
use crate::outcome::diagnostic::{Explanation, Severity};

pub(super) static CEREMONY: Rule = Rule {
    meta: Meta {
        name: "ceremony",
        reports_as: None,
        description: "A phrase that announces an explanation, such as `Note that`.",
        explanation: Explanation {
            coverage: &[
                "The rule reports a phrase that announces an explanation, such as `Note that`, `Under the hood` and `At a high level`.",
                "`Note that` and `Please note` count only at the start of a sentence.",
            ],
            reason: &["The announcement is not the explanation, and the sentence says the same without it."],
            resolution: &["Delete the phrase, and retain the rest of the sentence."],
        },
        message: "Throat-clearing: '%s'. Delete the frame, and retain the point.",
        severity: Severity::Suggestion,
        applies_to: RuleScope::All,
        examples: Examples {
            positive: &["Note that the cache clears on restart.", "Under the hood, the solver runs twice."],
            negative: &[
                "The cache clears on restart.",
                "The solver runs twice.",
                "Add a release note that lists the fix.",
                "Keep a please note label in the template.",
            ],
        },
    },
    matcher: &MATCHER,
};

static MATCHER: Phrases = Phrases::new(PhraseSpec {
    boundary: Boundary::Unicode,
    plain: &[
        "it's worth noting",
        "it is worth noting",
        "it's important to (note|remember|understand|recognize)",
        "it is important to (note|remember|understand|recognize)",
        "under the hood",
        "behind the scenes",
        "at a high level",
        "simply put",
        "in essence",
        "essentially,",
        "effectively,",
        "conceptually,",
        "in other words",
        "that is to say",
        "put (simply|differently|another way)",
        "to be clear",
        "(bear|keep) in mind",
        "as (mentioned|noted) (above|earlier|previously)",
    ],
    entries: &[Entry::new("note that").at_sentence_start(), Entry::new("please note").at_sentence_start()],
});
