// SPDX-License-Identifier: MIT

use super::super::engine::{Kind, RegexMatcher, RegexSpec};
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
            positive: &["The parser wants a trailing newline.", "This module is responsible for glyph layout."],
            negative: &["The parser fails without a trailing newline.", "This module computes glyph layout."],
        },
    },
    matcher: &MATCHER,
};

static MATCHER: RegexMatcher = RegexMatcher::new(RegexSpec {
    kind: Kind::Existence,
    ascii: false,
    ignore_case: true,
    tokens: &[
        r"\b(?:knows|know)\s+(?:about|how\s+to)\b",
        r"\bis\s+aware\s+of\b",
        r"\b(?:wants|prefers|expects|likes)\s+(?:a|an|the|to)\b",
        r"\b(?:decides|chooses)\s+to\b",
        r"\bis\s+happy\s+to\b",
        r"\bwill\s+complain\b",
        r"\bdoes\s*n.t\s+like\b",
        r"\bcares\s+about\b",
        r"\bis\s+responsible\s+for\b",
    ],
    exceptions: &[],
    classes: &[],
});
