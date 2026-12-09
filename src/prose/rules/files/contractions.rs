// SPDX-License-Identifier: MIT

use super::super::engine::{Kind, RegexMatcher, RegexSpec};
use super::super::rule::{Examples, Meta, Reads, Rule};
use crate::diagnostic::Severity;

pub(super) static CONTRACTIONS: Rule = Rule {
    meta: Meta {
        name: "Contractions",
        reports_as: None,
        description: "A contraction.",
        notes: &[
            "Do not use contractions, because non-native readers parse expanded forms reliably.",
            "A possessive 's (such as `recipe's`) is excluded.",
            "Only the 's contractions of pronouns and `let's` match.",
        ],
        message: "Expand the contraction '%s'.",
        level: Severity::Error,
        reads: Reads::Default,
        examples: Examples {
            positive: &["Do not assume it's empty.", "We'll skip files that don't match."],
            negative: &["Check the recipe's output and the user's font.", "Do not assume it is empty."],
        },
    },
    matcher: &MATCHER,
};

static MATCHER: RegexMatcher = RegexMatcher::new(RegexSpec {
    kind: Kind::Existence,
    ascii: false,
    ignore_case: true,
    tokens: &[
        r"\b\w+n['’]t\b",
        r"\b\w+['’](?:re|ve|ll|d)\b",
        r"\b(?:it|that|there|here|what|who|he|she|let)['’]s\b",
        r"\b(?:I|you|we|they)['’](?:m|re|ve|ll|d)\b",
    ],
    exceptions: &[],
    classes: &[],
});
