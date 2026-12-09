// SPDX-License-Identifier: MIT

use super::super::engine::{Kind, RegexMatcher, RegexSpec};
use super::super::rule::{Examples, Meta, Reads, Rule};
use crate::diagnostic::Severity;

pub(super) static RESTATES_CODE: Rule = Rule {
    meta: Meta {
        name: "RestatesCode",
        reports_as: None,
        description: "A comment that repeats the code.",
        notes: &[
            "Docstrings and comments that paraphrase the line below them.",
            "A comment earns its place by saying something that the code cannot say.",
            "For example, it says why the code takes this approach, what breaks otherwise, or which constraint forced the shape.",
            "A comment that re-reads the signature in prose costs a line and pays nothing.",
        ],
        message: "'%s' repeats the code. Rewrite the sentence to remove the repetition and keep each claim the reader needs.",
        level: Severity::Error,
        reads: Reads::Default,
        examples: Examples {
            positive: &["This function returns the merged font.", "Iterate over all glyphs in the table."],
            negative: &[
                "Return early because an empty table breaks FreeType.",
                "Skip the record that this function returns.",
                "This function does neither, because callers expect raw units.",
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
        r"(?<!that\s)\bThis\s+(?:function|method|class|helper|module|file|script|property|field)\s+(?:is\s+responsible\s+for\s+|simply\s+|just\s+)?(?:return(?:s|ing)?|tak(?:e|es|ing)|accept(?:s|ing)?|do(?:es|ing)?(?!\s+(?:neither|not)\b)|handl(?:e|es|ing)|manag(?:e|es|ing)|perform(?:s|ing)?|provid(?:e|es|ing)|allow(?:s|ing)?|enabl(?:e|es|ing)|represent(?:s|ing)?|stor(?:e|es|ing)|hold(?:s|ing)?)\b",
        r"\b(?:Helper|Utility|Convenience)\s+(?:function|method|class|type)\b",
        r"\bA\s+(?:simple|small|thin|lightweight)\s+wrapper\s+(?:around|for|over)\b",
        r"\b(?:Simply|Just)\s+returns?\b",
        r"\b(?:Loop\s+through|Iterate\s+over)\s+(?:the|each|all|every)\b",
        r"\bCreate\s+a\s+new\s+instance\s+of\b",
        r"\b(?:Set|Get)\s+the\s+value\s+of\b",
        r"\bInitializ(?:e|es|ing)\s+the\s+\w+\s+(?:variable|field|list|array|dictionary|map)\b",
        r"\bReturn\s+the\s+result\b",
        r"\bIncrement\s+(?:the\s+)?\w+\s+by\s+(?:one|1)\b",
    ],
    exceptions: &[],
    classes: &[],
});
