// SPDX-License-Identifier: MIT

use super::super::engine::{Kind, RegexMatcher, RegexSpec};
use super::super::rule::{Examples, Meta, Reads, Rule};
use crate::diagnostic::Severity;

pub(super) static METAPHOR: Rule = Rule {
    meta: Meta {
        name: "Metaphor",
        reports_as: None,
        description: "An analogy in place of a mechanism.",
        notes: &[
            "Metaphor in place of mechanism.",
            "The failure this rule exists for:",
            "```",
            "Reads as the provenance for the firm grain-matched against the fund.",
            "Load bearing against the user's request for firm context.",
            "```",
            "Every word is English, but none of them say what the code does.",
            "An agent reaches for analogy when it summarizes rather than explains.",
            "So these phrases cluster exactly where a comment is least useful.",
            "To test a flagged line, delete it.",
            "If the reader lost nothing, the line was decoration.",
            "If the reader lost the reason, rewrite the line with the mechanism named.",
        ],
        message: "Metaphor instead of mechanism: '%s'. Say what it does.",
        level: Severity::Error,
        reads: Reads::Default,
        examples: Examples {
            positive: &["You can think of this queue as a ring.", "This field acts as a lock."],
            negative: &[
                "This queue stores items in a fixed-size ring.",
                "This field guards concurrent writes.",
                "The parser reads the value as a float.",
                "The parser reads the header as an integer.",
                "Store a sentinel byte at the end.",
                "Return the sentinel if the option has no default.",
            ],
        },
    },
    matcher: &MATCHER,
};

static MATCHER: RegexMatcher = RegexMatcher::new(RegexSpec {
    kind: Kind::Existence,
    ascii: true,
    ignore_case: true,
    tokens: &[
        r"\breads?\s+as\s+(?:the|an)\b",
        r"\breads?\s+as\s+(?:a|an)\s+(?!(?:float|int|integer|string|bool|boolean|byte|bytes|char|number|list|map|dict|set|struct|table|record|stream|file|vector|array|slice|tuple|object|value|pointer|buffer|token|node)\b)",
        r"\bthink\s+of\s+(?:this|it|that|these)\s+as\b",
        r"\byou\s+can\s+think\s+of\b",
        r"\bis\s+(?:essentially|basically|effectively|conceptually)\s+(?:a|an|the)\b",
        r"\bacts?\s+(?:as|like)\s+(?:a|an|the)\b",
        r"\bbehaves?\s+like\s+(?:a|an|the)\b",
        r"\bstands?\s+in\s+for\b",
        r"\bmuch\s+like\s+(?:a|an|the)\b",
        r"\bakin\s+to\b",
        r"\banalogous\s+to\b",
        r"\bthe\s+\w+\s+equivalent\s+of\b",
        r"\bin\s+the\s+same\s+way\s+that\b",
        r"\bload[-\s]bearing\b(?!\s+(?:wall|walls|beam|beams|column|columns|member|members|structure|capacity))",
        r"(?<!SLSA\s)(?<!build\s)(?<!data\s)(?<!artifact\s)(?<!image\s)(?<!package\s)(?<!chain\s)(?<!file\s)(?<!Git\s)\bprovenance\b",
        r"\bgrain[-\s]matched\b",
        r"\bgrain\s+of\s+(?:truth|salt)\b",
        r"\b(?:against|with|matched\s+against)\s+the\s+grain\b",
        r"\bthe\s+shape\s+of\s+the\b",
        r"\bsurface\s+area\s+of\b",
        r"\bthe\s+\w+\s+story\b",
        r"\bfirst[-\s]class\s+(?:citizen|concept|notion)\b",
    ],
    exceptions: &[],
    classes: &[],
});
