// SPDX-License-Identifier: MIT

use super::super::phrases::{Boundary, PhraseSpec, Phrases};
use super::super::rule::{Examples, Meta, Reads, Rule};
use crate::diagnostic::Severity;

pub(super) static ANTHROPOMORPHISM: Rule = Rule {
    meta: Meta {
        name: "Anthropomorphism",
        reports_as: None,
        description: "Code with intentions, such as wants to.",
        notes: &[
            "Giving code intentions that it does not have.",
            "`The parser wants a trailing newline` is shorthand that hides the actual rule.",
            "The rule is that the parser reports an error without a trailing newline.",
            "Intent language reads fluently but leaves the reader unable to predict the behavior.",
        ],
        message: "Code does not have intentions: '%s'. State the behavior.",
        level: Severity::Suggestion,
        reads: Reads::Default,
        examples: Examples {
            positive: &[
                "The parser wants a trailing newline.",
                "This module is responsible for glyph layout.",
                "The solver doesn't like empty input.",
                "The solver does not like empty input.",
            ],
            negative: &["The parser fails without a trailing newline.", "This module computes glyph layout."],
        },
    },
    matcher: &MATCHER,
};

static MATCHER: Phrases = Phrases::new(PhraseSpec {
    boundary: Boundary::Unicode,
    plain: &[
        "(knows|know) (about|how to)",
        "is aware of",
        "(wants|prefers|expects|likes) (a|an|the|to)",
        "(decides|chooses) to",
        "is happy to",
        "will complain",
        "does(n't| not) like",
        "cares about",
        "is responsible for",
    ],
    entries: &[],
});
