// SPDX-License-Identifier: MIT

use super::super::phrases::{Boundary, PhraseSpec, Phrases};
use super::super::rule::{Examples, Meta, Reads, Rule};
use crate::diagnostic::Severity;

pub(super) static VAGUE_REASONS: Rule = Rule {
    meta: Meta {
        name: "VagueReasons",
        reports_as: None,
        description: "A reason without the reason.",
        notes: &[
            "A reason given without giving the reason.",
            "`for various reasons` and `due to the nature of the system` occupy the slot where the explanation belongs.",
            "If nobody knows the reason any more, write `nobody remembers why`.",
            "That is more useful than a phrase that implies that someone knows the reason.",
        ],
        message: "Non-reason: '%s'. Give the reason if the code or its history shows it, or ask for it.",
        level: Severity::Error,
        reads: Reads::Default,
        examples: Examples {
            positive: &["Skip this check for performance reasons.", "Keep the old flag for legacy reasons."],
            negative: &["Skip this check because hashing 10,000 glyphs takes 400 ms."],
        },
    },
    matcher: &MATCHER,
};

static MATCHER: Phrases = Phrases::new(PhraseSpec {
    boundary: Boundary::Ascii,
    plain: &[
        "for (various|obvious|a variety of) reasons",
        "due to the nature of",
        "for performance reasons",
        "for safety reasons",
        "as (one would |)expect(ed|)",
        "this is by design",
        "for legacy reasons",
    ],
    entries: &[],
});
