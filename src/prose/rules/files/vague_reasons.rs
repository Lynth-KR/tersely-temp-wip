// SPDX-License-Identifier: MIT

use super::super::engine::{Kind, RegexMatcher, RegexSpec};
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

static MATCHER: RegexMatcher = RegexMatcher::new(RegexSpec {
    kind: Kind::Existence,
    ascii: true,
    ignore_case: true,
    tokens: &[
        r"\bfor\s+(?:various|obvious|a\s+variety\s+of)\s+reasons\b",
        r"\bdue\s+to\s+the\s+nature\s+of\b",
        r"\bfor\s+performance\s+reasons\b",
        r"\bfor\s+safety\s+reasons\b",
        r"\bas\s+(?:one\s+would\s+)?expect(?:ed)?\b",
        r"\bthis\s+is\s+by\s+design\b",
        r"\bfor\s+legacy\s+reasons\b",
    ],
    exceptions: &[],
    classes: &[],
});
