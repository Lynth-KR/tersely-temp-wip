// SPDX-License-Identifier: MIT

use super::super::phrases::{Boundary, PhraseSpec, Phrases};
use super::super::rule::{Examples, Meta, Rule, RuleScope};
use crate::outcome::diagnostic::{Explanation, Severity};

pub(super) static PRODUCT_CENTRIC: Rule = Rule {
    meta: Meta {
        name: "product-centric",
        reports_as: None,
        description: "A product that allows, enables, lets or permits a user.",
        explanation: Explanation {
            coverage: &[
                "The rule reports a phrase in which a product permits something to a user, such as `allows you to` and `lets users`.",
                "A comment can also ask the implementer to allow something, such as `Allow the user to edit the file.`.",
                "The rule cannot distinguish the two, so its severity is `suggestion`.",
            ],
            reason: &[
                "In `The flag allows you to skip the cache`, the subject is the product, and the reader is only its object.",
            ],
            resolution: &[
                "- Write what the reader does, such as `Pass the flag to skip the cache.`.",
                "- If a comment asks the implementer to permit something, retain the phrase.",
            ],
        },
        message: "Product-centric: '%s'. Say what the reader does.",
        severity: Severity::Suggestion,
        applies_to: RuleScope::All,
        examples: Examples {
            positive: &["This flag allows you to skip the cache.", "The option lets users pick a mode."],
            negative: &[
                "Pass the flag to skip the cache.",
                "Pick a mode with the option.",
                "The option lets the parser skip a tab.",
            ],
        },
    },
    matcher: &MATCHER,
};

static MATCHER: Phrases = Phrases::new(PhraseSpec {
    boundary: Boundary::Ascii,
    plain: &["(allow(s|)|enable(s|)|let(s|)|permit(s|)) (you|customer(s|)|the customer|the user|users)"],
    entries: &[],
});
