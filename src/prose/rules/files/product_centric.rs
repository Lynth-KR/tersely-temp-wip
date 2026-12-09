// SPDX-License-Identifier: MIT

use super::super::engine::{Kind, RegexMatcher, RegexSpec};
use super::super::rule::{Examples, Meta, Reads, Rule};
use crate::diagnostic::Severity;

pub(super) static PRODUCT_CENTRIC: Rule = Rule {
    meta: Meta {
        name: "ProductCentric",
        reports_as: None,
        description: "A product that allows, enables, lets or permits a user.",
        notes: &[
            "`The flag allows you to skip the cache` makes the product the subject and the reader its object.",
            "Write what the reader does: `Pass the flag to skip the cache.`",
            "The level is `suggestion` on purpose, because a comment can ask the implementer to allow something, such as `Allow the user to edit the file.`, and the rule cannot tell that from a statement about a product.",
        ],
        message: "Product-centric: '%s'. Say what the reader does.",
        level: Severity::Suggestion,
        reads: Reads::Default,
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

static MATCHER: RegexMatcher = RegexMatcher::new(RegexSpec {
    kind: Kind::Existence,
    ascii: true,
    ignore_case: true,
    tokens: &[r"\b(?:allows?|enables?|lets?|permits?)\s+(?:you|customers?|the\s+customer|the\s+user|users)\b"],
    exceptions: &[],
    classes: &[],
});
