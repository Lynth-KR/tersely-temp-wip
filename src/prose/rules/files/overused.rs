// SPDX-License-Identifier: MIT

use super::super::engine::{Kind, RegexMatcher, RegexSpec};
use super::super::rule::{Examples, Meta, Reads, Rule};
use crate::diagnostic::Severity;

pub(super) static OVERUSED: Rule = Rule {
    meta: Meta {
        name: "Overused",
        reports_as: None,
        description: "A word that generated text overuses.",
        notes: &[
            "Words that are legitimate English but wildly overrepresented in generated prose.",
            "The level is `suggestion` on purpose, because one of these words can be exactly right in a given sentence.",
            "The signal is density, not any single hit.",
        ],
        message: "Overused word: '%s'. Use a plain word that says what it means, or cut it.",
        level: Severity::Suggestion,
        reads: Reads::Default,
        examples: Examples {
            positive: &["Leverage a robust pipeline to streamline builds."],
            negative: &[
                "Use a single pipeline to speed up builds.",
                "Replace spaces with an underscore.",
                "Identifier names allow underscores.",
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
        r"\brobust\b",
        r"\bseamless(?:ly)?\b",
        r"\bholistic(?:ally)?\b",
        r"\bmyriad\b",
        r"\bplethora\b",
        r"\bcutting[-\s]edge\b",
        r"\bstate[-\s]of[-\s]the[-\s]art\b",
        r"\bcomprehensive(?:ly)?\b",
        r"\bmeticulous(?:ly)?\b",
        r"\bprofound(?:ly)?\b",
        r"\btransformative\b",
        r"\bunprecedented\b",
        r"\bintricate(?:ly)?\b",
        r"\bmultifaceted\b",
        r"\bnuanced\b",
        r"\bpivotal\b",
        r"\bcrucial(?:ly)?\b",
        r"\bvital(?:ly)?\b",
        r"\belevat(?:e|es|ed|ing)\b",
        r"\bempower(?:s|ed|ing)?\b",
        r"\bfoster(?:s|ed|ing)?\b",
        r"\bfacilitat(?:e|es|ed|ing)\b",
        r"\bunderscor(?:ed|ing)\b",
        r"\bunderscores?\s+(?:the|this|that|a|an|how|why)\b",
        r"\bleverag(?:e|es|ed|ing)\b",
        r"\butiliz(?:e|es|ed|ing|ation)\b",
        r"\bshowcas(?:e|es|ed|ing)\b",
        r"\bspearhead(?:s|ed|ing)?\b",
        r"\bstreamlin(?:e|es|ed|ing)\b",
        r"\bbolster(?:s|ed|ing)?\b",
        r"\bgarner(?:s|ed|ing)?\b",
        r"\bglean(?:s|ed|ing)?\b",
        r"\ba\s+wealth\s+of\b",
        r"\bplays\s+a\s+(?:key|crucial|vital|pivotal|critical)\s+role\b",
        r"\bserves\s+as\s+a\b",
        r"\bstands\s+as\s+a\b",
        r"\bin\s+the\s+world\s+of\b",
    ],
    exceptions: &[],
    classes: &[],
});
