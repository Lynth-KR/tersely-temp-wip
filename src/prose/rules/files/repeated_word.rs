// SPDX-License-Identifier: MIT

use super::super::engine::{Kind, RegexMatcher, RegexSpec};
use super::super::rule::{Examples, Meta, Reads, Rule};
use crate::diagnostic::Severity;

pub(super) static REPEATED_WORD: Rule = Rule {
    meta: Meta {
        name: "RepeatedWord",
        reports_as: None,
        description: "A function word that repeats right after itself.",
        notes: &[
            "A function word that stands twice in a row, such as `the the`, is a slip of the writer, and a reader stumbles on it, most of all when a line break falls between the two.",
            "Delete one of the two.",
            "The rule reads function words only, because a repeated name or value is normal in code, such as `x x` in a rewrite pattern or `0 0` in a table.",
            "`that that` is correct English, so it is no finding.",
            "A pair that a slash or a hyphen touches, such as `logical-and and` or `for for/each`, is no repeat.",
        ],
        message: "'%s' is repeated. Delete one of the two.",
        level: Severity::Warning,
        reads: Reads::Default,
        examples: Examples {
            positive: &["The the buffer is full.", "We copy the\nthe buffer."],
            negative: &[
                "The buffer is full.",
                "The value is 0 0.",
                "Pass x x to the macro.",
                "Say that that case is rare.",
                "It is useful for for/each loops.",
                "Logical-and and logical-or do not inline.",
            ],
        },
    },
    matcher: &MATCHER,
};

static MATCHER: RegexMatcher = RegexMatcher::new(RegexSpec {
    kind: Kind::Existence,
    ascii: true,
    ignore_case: true,
    tokens: &[r"(?<![-/])\b(the|to|and|of|in|on|is|it|be|that|with|for|as|at|by|this|are|was|not)\s+\1\b(?![-/])"],
    exceptions: &[r"that\s+that"],
    classes: &[],
});
