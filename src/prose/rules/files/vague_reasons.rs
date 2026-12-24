// SPDX-License-Identifier: MIT

use super::super::phrases::{Boundary, PhraseSpec, Phrases};
use super::super::rule::{Examples, Meta, Rule, RuleScope};
use crate::outcome::diagnostic::{Explanation, Severity};

pub(super) static VAGUE_REASONS: Rule = Rule {
    meta: Meta {
        name: "vague-reasons",
        reports_as: None,
        description: "A reason without the reason.",
        explanation: Explanation {
            coverage: &[
                "The rule reports a phrase in the place of a reason or a result, such as `for various reasons`, `this is by design` or `as expected`.",
            ],
            reason: &["The text claims that a reason exists and does not state it."],
            resolution: &[
                "- State the reason or the expected result if the code or its history shows it.",
                "- If the text already states it, delete the phrase.",
                "- If neither shows the reason, ask for it.",
                "- If nobody knows the reason, write that, because a vague phrase implies that someone knows it.",
            ],
        },
        message: "'%s' does not state the reason or the expected result. State it if the code or its history shows it, delete the phrase if the text already states it, or ask for it.",
        severity: Severity::Error,
        applies_to: RuleScope::All,
        examples: Examples {
            positive: &["Skip this check for performance reasons.", "Keep the old flag for legacy reasons."],
            negative: &["Skip this check because hashing 10,000 glyphs takes 400 ms."],
        },
    },
    matcher: &MATCHER,
};

static MATCHER: Phrases = Phrases::new(PhraseSpec {
    boundary: Boundary::Ascii,
    plain: &[
        "for (various|obvious|a variety of) reasons",
        "due to the nature of",
        "for performance reasons",
        "for safety reasons",
        "as (one would |)expect(ed|)",
        "this is by design",
        "for legacy reasons",
    ],
    entries: &[],
});
