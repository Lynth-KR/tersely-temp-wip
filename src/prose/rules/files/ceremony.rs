// SPDX-License-Identifier: MIT

use super::super::engine::{Kind, RegexMatcher, RegexSpec};
use super::super::rule::{Examples, Meta, Reads, Rule};
use crate::diagnostic::Severity;

pub(super) static CEREMONY: Rule = Rule {
    meta: Meta {
        name: "Ceremony",
        reports_as: None,
        description: "A frame before the point, such as Note that.",
        notes: &[
            "Throat-clearing before the actual point.",
            "`Note that`, `Under the hood`, and `At a high level` each announce that an explanation is coming.",
            "Such a phrase is not the explanation itself.",
            "Cut the frame and keep the sentence, which survives every time.",
        ],
        message: "Throat-clearing: '%s'. Cut the frame, keep the point.",
        level: Severity::Suggestion,
        reads: Reads::Default,
        examples: Examples {
            positive: &["Note that the cache clears on restart.", "Under the hood, the solver runs twice."],
            negative: &["The cache clears on restart.", "The solver runs twice."],
        },
    },
    matcher: &MATCHER,
};

static MATCHER: RegexMatcher = RegexMatcher::new(RegexSpec {
    kind: Kind::Existence,
    ascii: false,
    ignore_case: true,
    tokens: &[
        r"\bNote\s+that\b",
        r"\bPlease\s+note\b",
        r"\bit.s\s+worth\s+noting\b",
        r"\bit\s+is\s+worth\s+noting\b",
        r"\bit.s\s+important\s+to\s+(?:note|remember|understand|recognize)\b",
        r"\bit\s+is\s+important\s+to\s+(?:note|remember|understand|recognize)\b",
        r"\bunder\s+the\s+hood\b",
        r"\bbehind\s+the\s+scenes\b",
        r"\bat\s+a\s+high\s+level\b",
        r"\bsimply\s+put\b",
        r"\bin\s+essence\b",
        r"\bessentially,",
        r"\beffectively,",
        r"\bconceptually,",
        r"\bin\s+other\s+words\b",
        r"\bthat\s+is\s+to\s+say\b",
        r"\bput\s+(?:simply|differently|another\s+way)\b",
        r"\bto\s+be\s+clear\b",
        r"\b(?:bear|keep)\s+in\s+mind\b",
        r"\bas\s+(?:mentioned|noted)\s+(?:above|earlier|previously)\b",
    ],
    exceptions: &[],
    classes: &[],
});
