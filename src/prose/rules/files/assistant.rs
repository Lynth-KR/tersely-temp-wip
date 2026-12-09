// SPDX-License-Identifier: MIT

use super::super::engine::{Kind, RegexMatcher, RegexSpec};
use super::super::rule::{Examples, Meta, Reads, Rule};
use crate::diagnostic::Severity;

pub(super) static ASSISTANT: Rule = Rule {
    meta: Meta {
        name: "Assistant",
        reports_as: None,
        description: "Chat-assistant voice.",
        notes: &[
            "Chat-assistant voice in committed prose, such as PR descriptions, commit bodies, and docs pasted from a model.",
            "This is almost never intentional, so the level is error.",
        ],
        message: "Assistant voice in committed prose: '%s'. Delete it.",
        level: Severity::Error,
        reads: Reads::Default,
        examples: Examples {
            positive: &["Great catch! I hope this helps.", "Feel free to ask if you have any questions."],
            negative: &["Fix the off-by-one bound in the loop."],
        },
    },
    matcher: &MATCHER,
};

static MATCHER: RegexMatcher = RegexMatcher::new(RegexSpec {
    kind: Kind::Existence,
    ascii: false,
    ignore_case: true,
    tokens: &[
        r"\b(?:great|excellent|good)\s+(?:question|point|catch)\b",
        r"\byou.re\s+absolutely\s+(?:right|correct)\b",
        r"\bI\s+apologize\s+for\s+(?:the|any)\s+confusion\b",
        r"\bI\s+hope\s+this\s+helps\b",
        r"\blet\s+me\s+know\s+if\s+you\s+(?:have\s+any|need)\b",
        r"\bfeel\s+free\s+to\s+(?:ask|reach\s+out|let\s+me\s+know)\b",
        r"\bas\s+an\s+AI\b",
        r"\bI.d\s+be\s+happy\s+to\b",
        r"\bcertainly!",
        r"\bof\s+course!",
        r"\bhere.s\s+(?:a\s+breakdown|the\s+breakdown|what\s+I|how\s+it\s+works)\b",
        r"\bin\s+summary,",
    ],
    exceptions: &[],
    classes: &[],
});
