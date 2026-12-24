// SPDX-License-Identifier: MIT

use super::super::phrases::{Boundary, Entry, PhraseSpec, Phrases};
use super::super::rule::{Examples, Meta, Rule, RuleScope};
use crate::outcome::diagnostic::{Explanation, Severity};

pub(super) static EMPTY_QUALIFIERS: Rule = Rule {
    meta: Meta {
        name: "empty-qualifiers",
        reports_as: None,
        description: "An adjective that narrows nothing.",
        explanation: Explanation {
            coverage: &[
                "The rule reports a qualifier that narrows nothing, such as `the appropriate handler`, `the given request`, `as needed` and `if applicable`.",
            ],
            reason: &[
                "Such a qualifier leaves open which thing, when or how.",
                "In `Returns the appropriate handler for the given request`, no word says which handler is appropriate.",
            ],
            resolution: &[
                "- Name the thing, such as the parameter in place of `the given value`.",
                "- State the condition in place of `as needed` or `if applicable`.",
                "- Delete the qualifier if the sentence has the same meaning without it.",
                "- If the code does not show the fact, ask for it.",
            ],
        },
        message: "'%s' leaves open which one, when or how. Name the thing, the condition or the manner if the code shows it, delete the qualifier if the sentence has the same meaning without it, or ask for the missing fact.",
        severity: Severity::Error,
        applies_to: RuleScope::All,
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
