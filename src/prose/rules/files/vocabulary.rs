// SPDX-License-Identifier: MIT

use super::super::engine::{Kind, RegexMatcher, RegexSpec};
use super::super::rule::{Examples, Meta, Reads, Rule};
use crate::diagnostic::Severity;

pub(super) static VOCABULARY: Rule = Rule {
    meta: Meta {
        name: "Vocabulary",
        reports_as: None,
        description: "A phrase that marks generated text.",
        notes: &[
            "Note on whitespace: every multi-word pattern uses `\\s+` rather than a literal space.",
            "Markdown prose is usually hard-wrapped, so a literal space fails silently on a phrase that straddles a line break.",
        ],
        message: "Stock word: '%s'. Use the plain word that says what it means, or cut it.",
        level: Severity::Error,
        reads: Reads::Default,
        examples: Examples {
            positive: &["Let's dive in and unlock the power of fonts.", "This change is a game-changer."],
            negative: &["Read the configuration and load each font."],
        },
    },
    matcher: &MATCHER,
};

static MATCHER: RegexMatcher = RegexMatcher::new(RegexSpec {
    kind: Kind::Existence,
    ascii: true,
    ignore_case: true,
    tokens: &[
        r"\bdelv(?:e|es|ed|ing)\b",
        r"\btapestry\b",
        r"\ba\s+testament\s+to\b",
        r"\bin\s+the\s+realm\s+of\b",
        r"\btreasure\s+trove\b",
        r"\bever[-\s]evolving\b",
        r"\brapidly\s+evolving\b",
        r"\bfast[-\s]paced\s+world\b",
        r"\bin\s+today(?:\x27|’)s\s+[\w\s]{0,20}world\b",
        r"\bnavigat(?:e|es|ing)\s+the\s+(?:complex|complexit|landscape|world|maze|nuance)",
        r"\bunlock(?:s|ing)?\s+the\s+(?:potential|power|secret)",
        r"\bharness(?:es|ing)?\s+the\s+power\b",
        r"\bembark(?:s|ing)?\s+on\s+(?:a|this|the)\s+journey\b",
        r"\bat\s+the\s+intersection\s+of\b",
        r"\b(?:lies|sits|stands)\s+at\s+the\s+(?:heart|core|center|centre)\s+of\b",
        r"\bgame[-\s]?chang(?:er|ers|ing)\b",
        r"\brevolutioniz(?:e|es|ed|ing)\b",
        r"\bparadigm\s+shift\b",
        r"\bsynerg(?:y|ies|istic)\b",
        r"\blow[-\s]hanging\s+fruit\b",
        r"\bmov(?:e|es|ing)\s+the\s+needle\b",
        r"\bdouble[-\s]edged\s+sword\b",
        r"\bsilver\s+bullet\b",
        r"\bnorth\s+star\b",
        r"\bneedless\s+to\s+say\b",
        r"\brest\s+assured\b",
        r"\bbuckle\s+up\b",
        r"\bpicture\s+this\b",
        r"\blet(?:\x27|’)s\s+dive\s+in\b",
        r"\b(?:deep\s+dive|dive\s+deep)\s+into\b",
        r"\bin\s+conclusion\b",
        r"\bto\s+sum\s+(?:up|it\s+up)\b",
        r"\bthe\s+bottom\s+line\s+is\b",
        r"\bboils\s+down\s+to\b",
        r"\bwhether\s+you(?:\x27|’)re\s+a\s+[\w\s,]{0,40}\s+or\s+a\b",
    ],
    exceptions: &[],
    classes: &[],
});
