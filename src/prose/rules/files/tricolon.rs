// SPDX-License-Identifier: MIT

use super::super::engine::{Kind, RegexMatcher, RegexSpec};
use super::super::rule::{Examples, Meta, Reads, Rule};
use crate::diagnostic::Severity;

pub(super) static TRICOLON: Rule = Rule {
    meta: Meta {
        name: "Tricolon",
        reports_as: None,
        description: "Three adverbs or three comparatives in a row.",
        notes: &[
            "The rule-of-three habit: three parallel modifiers where one is enough.",
            "The rule is deliberately narrow (adverb and comparative triples only).",
            "Plain three-item lists are normal English, so the rule does not flag them.",
        ],
        message: "Three items in a row: '%s'. Keep each item that makes a claim of its own, and cut the rest.",
        level: Severity::Suggestion,
        reads: Reads::Default,
        examples: Examples {
            positive: &["The parser runs quickly, cleanly, and reliably."],
            negative: &["The parser validates headers, tables, and glyphs."],
        },
    },
    matcher: &MATCHER,
};

static MATCHER: RegexMatcher = RegexMatcher::new(RegexSpec {
    kind: Kind::Existence,
    ascii: true,
    ignore_case: true,
    tokens: &[
        r"\b\w+ly,\s+\w+ly,\s+and\s+\w+ly\b",
        r"\b(?:more|less)\s+\w+,\s+(?:more|less)\s+\w+,\s+and\s+(?:more|less)\s+\w+\b",
        r"\b\w+er,\s+\w+er,\s+and\s+\w+er\b",
    ],
    exceptions: &[],
    classes: &[],
});
