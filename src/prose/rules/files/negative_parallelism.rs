// SPDX-License-Identifier: MIT

use super::super::engine::{Kind, RegexMatcher, RegexSpec};
use super::super::rule::{Examples, Meta, Reads, Rule};
use crate::diagnostic::Severity;

pub(super) static NEGATIVE_PARALLELISM: Rule = Rule {
    meta: Meta {
        name: "NegativeParallelism",
        reports_as: None,
        description: "The pattern It is not just X, it is Y.",
        notes: &[
            "The construction `It's not just X — it's Y.` is the most reliable structural tell.",
            "It survives every vocabulary filter, because none of the words are unusual.",
            "The gap classes below allow newlines.",
            "This construction almost always straddles a line break in hard-wrapped prose.",
        ],
        message: "Negative parallelism: '%s'. State each distinct claim directly.",
        level: Severity::Error,
        reads: Reads::Default,
        examples: Examples {
            positive: &["It is not just a linter — it is a workflow.", "This is not only faster but also safer."],
            negative: &[
                "This linter checks style and reports errors.",
                "This value is not the user's setting. It is cleared on reset.",
                "The pointer is not null. It is the head of the list.",
            ],
        },
    },
    matcher: &MATCHER,
};

static MATCHER: RegexMatcher = RegexMatcher::new(RegexSpec {
    kind: Kind::Existence,
    ascii: false,
    ignore_case: true,
    tokens: &[
        r"\b(?:(?:is|are|was|were|it.s|they.re)\s+not|isn.t|aren.t|wasn.t|weren.t)\s+(?:just|only|merely|simply)\b[^.!?]{0,80}[—–,;:]\s*(?:it.s|they.re|it\s+is|they\s+are|but|rather)\b",
        r"\b(?:isn.t|aren.t|wasn.t|weren.t|is\s+not|are\s+not)\s+(?:a|an|the)\b[^.!?]{0,60}\.\s+(?:It.s|They.re|It\s+is|They\s+are)\s+(?:a|an|the)\b",
        r"\bnot\s+only\b[^.!?]{0,80}\bbut\s+also\b",
        r"\bnot\s+(?:just|merely|simply)\s+(?:about|a|an|the)\b[^.!?]{0,60}[—–,]\s*but\b",
        r"\bless\s+about\b[^.!?]{0,60}\band\s+more\s+about\b",
    ],
    exceptions: &[],
    classes: &[],
});
