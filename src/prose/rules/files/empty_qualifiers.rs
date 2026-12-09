// SPDX-License-Identifier: MIT

use super::super::phrases::{Boundary, Entry, PhraseSpec, Phrases};
use super::super::rule::{Examples, Meta, Reads, Rule};
use crate::diagnostic::Severity;

pub(super) static EMPTY_QUALIFIERS: Rule = Rule {
    meta: Meta {
        name: "EmptyQualifiers",
        reports_as: None,
        description: "An adjective that narrows nothing.",
        notes: &[
            "Adjectives that narrow nothing.",
            "In `Returns the appropriate handler for the given request`, which handler does it mean?",
            "Appropriate to what?",
            "The qualifier is there because the sentence felt short, not because it carries a constraint.",
            "If you delete the adjective, the sentence means exactly the same thing.",
            "That is the tell.",
        ],
        message: "Vague qualifier: '%s'. Name the condition that it limits the claim to if the code shows it, delete it if it limits nothing, or ask what it limits.",
        level: Severity::Error,
        reads: Reads::Default,
        examples: Examples {
            positive: &["Select the appropriate handler for the given request.", "Format the output as needed."],
            negative: &["Select the HTTP handler for the POST request.", "Format the output as UTF-8."],
        },
    },
    matcher: &MATCHER,
};

static MATCHER: Phrases = Phrases::new(PhraseSpec {
    boundary: Boundary::Ascii,
    plain: &[
        "the (given|appropriate|relevant|necessary|proper|desired) {}",
        "any necessary {}",
        "as (appropriate|needed)",
        "if applicable",
        "where appropriate",
        "properly (configured|formatted|initialized|handled)",
    ],
    entries: &[Entry::new("various {}").not_in_slot(&["reasons"])],
});
