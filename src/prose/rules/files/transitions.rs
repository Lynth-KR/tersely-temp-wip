// SPDX-License-Identifier: MIT

use super::super::engine::{Kind, RegexMatcher, RegexSpec};
use super::super::rule::{Examples, Meta, Reads, Rule};
use crate::diagnostic::Severity;

pub(super) static TRANSITIONS: Rule = Rule {
    meta: Meta {
        name: "Transitions",
        reports_as: None,
        description: "A stock connective, such as Moreover.",
        notes: &[
            "Formal connectives that generated prose uses at every paragraph boundary.",
            "One of them is fine, but they cluster.",
        ],
        message: "Stock connective: '%s'. Cut it. If the sentences have a relation, such as a cause, name it with because or so.",
        level: Severity::Suggestion,
        reads: Reads::Default,
        examples: Examples {
            positive: &["Moreover, the cache persists across runs.", "That said, the parser rejects empty input."],
            negative: &["The cache persists across runs.", "The parser rejects empty input."],
        },
    },
    matcher: &MATCHER,
};

static MATCHER: RegexMatcher = RegexMatcher::new(RegexSpec {
    kind: Kind::Existence,
    ascii: true,
    ignore_case: false,
    tokens: &[
        r"\b(?:Moreover|Furthermore|Additionally|Notably|Importantly|Consequently|Nevertheless|Nonetheless),",
        r"\bAt\s+its\s+core,",
        r"\bUltimately,",
        r"\bThat\s+said,",
        r"\bWith\s+that\s+in\s+mind,",
    ],
    exceptions: &[],
    classes: &[],
});
