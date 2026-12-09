// SPDX-License-Identifier: MIT

use super::super::phrases::{Boundary, Entry, PhraseSpec, Phrases};
use super::super::rule::{Examples, Meta, Reads, Rule};
use crate::diagnostic::Severity;

pub(super) static CEREMONY: Rule = Rule {
    meta: Meta {
        name: "Ceremony",
        reports_as: None,
        description: "A frame before the point, such as Note that.",
        notes: &[
            "Throat-clearing before the actual point.",
            "`Note that`, `Under the hood`, and `At a high level` each announce that an explanation is coming.",
            "Such a phrase is not the explanation itself.",
            "Cut the frame and keep the sentence, which survives every time.",
            "`Note that` and `Please note` count at the start of a sentence only.",
        ],
        message: "Throat-clearing: '%s'. Cut the frame, keep the point.",
        level: Severity::Suggestion,
        reads: Reads::Default,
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
