// SPDX-License-Identifier: MIT

use super::super::engine::{Kind, RegexMatcher, RegexSpec};
use super::super::rule::{Examples, Meta, Reads, Rule};
use crate::diagnostic::Severity;

pub(super) static SELF_PRAISE: Rule = Rule {
    meta: Meta {
        name: "SelfPraise",
        reports_as: None,
        description: "A comment that rates the code.",
        notes: &[
            "Comments that rate the code instead of explaining it.",
            "Phrases such as `This ensures correctness`, `for better readability`, and `handles this gracefully` assert a virtue.",
            "The reader cannot check this virtue, and the compiler does not enforce it.",
            "Instead, say what breaks without the line.",
        ],
        message: "Self-praise: '%s'. Delete the praise, or state what breaks without it if the code shows it.",
        level: Severity::Error,
        reads: Reads::Default,
        examples: Examples {
            positive: &["Split this helper for better readability.", "Handle missing keys gracefully."],
            negative: &["Return an error when a key is missing."],
        },
    },
    matcher: &MATCHER,
};

static MATCHER: RegexMatcher = RegexMatcher::new(RegexSpec {
    kind: Kind::Existence,
    ascii: true,
    ignore_case: true,
    tokens: &[
        r"\bfor\s+(?:better\s+)?readability\b",
        r"\bfor\s+clarity\b",
        r"\bmore\s+maintainable\b",
        r"\bcleaner\s+and\s+more\b",
        r"\bbest\s+practices?\b",
        r"\b(?:gracefully|elegantly|seamlessly|robustly)\b",
        r"\bthis\s+ensures\s+that\b",
        r"\bensur(?:es|ing)\s+correctness\b",
        r"\b(?:properly|correctly)\s+handles?\b",
        r"\bhandles?\s+(?:this|it|the\s+case)\s+gracefully\b",
        r"\bmakes\s+the\s+code\s+(?:more|easier)\b",
        r"\bis\s+the\s+(?:cleanest|simplest|most\s+elegant)\s+way\b",
    ],
    exceptions: &[],
    classes: &[],
});
