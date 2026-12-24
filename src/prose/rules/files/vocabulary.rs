// SPDX-License-Identifier: MIT

use super::super::phrases::{Boundary, PhraseSpec, Phrases};
use super::super::rule::{Examples, Meta, Rule, RuleScope};
use crate::outcome::diagnostic::{Explanation, Severity};

pub(super) static VOCABULARY: Rule = Rule {
    meta: Meta {
        name: "vocabulary",
        reports_as: None,
        description: "A phrase that marks generated text.",
        explanation: Explanation {
            coverage: &[
                "The rule reports a phrase that marks generated text, such as `delve`, `tapestry` or `in conclusion`.",
                "The words of a phrase can be on different lines.",
            ],
            reason: &["Such a phrase marks the text as generated, and a plain word states the same fact."],
            resolution: &[
                "- Use the plain word that says what it means.",
                "- Delete the phrase if the sentence has the same meaning without it.",
            ],
        },
        message: "Stock word: '%s'. Use the plain word that says what it means, or cut it.",
        severity: Severity::Error,
        applies_to: RuleScope::All,
        examples: Examples {
            positive: &[
                "Let's dive in and unlock the power of fonts.",
                "This change is a game-changer.",
                "In today's fast moving and highly connected world, builds slow down.",
            ],
            negative: &["Read the configuration and load each font."],
        },
    },
    matcher: &MATCHER,
};

static MATCHER: Phrases = Phrases::new(PhraseSpec {
    boundary: Boundary::Ascii,
    plain: &[
        "delv(e|es|ed|ing)",
        "tapestry",
        "a testament to",
        "in the realm of",
        "treasure trove",
        "ever(-| )evolving",
        "rapidly evolving",
        "fast(-| )paced world",
        "in today's {0..6} world",
        "navigat(e|es|ing) the (complex|landscape|world|maze|nuance)*",
        "unlock(s|ing|) the (potential|power|secret)*",
        "harness(es|ing|) the power",
        "embark(s|ing|) on (a|this|the) journey",
        "at the intersection of",
        "(lies|sits|stands) at the (heart|core|center|centre) of",
        "game(-| |)chang(er|ers|ing)",
        "revolutioniz(e|es|ed|ing)",
        "paradigm shift",
        "synerg(y|ies|istic)",
        "low(-| )hanging fruit",
        "mov(e|es|ing) the needle",
        "double(-| )edged sword",
        "silver bullet",
        "north star",
        "needless to say",
        "rest assured",
        "buckle up",
        "picture this",
        "let's dive in",
        "(deep dive|dive deep) into",
        "in conclusion",
        "to sum (up|it up)",
        "the bottom line is",
        "boils down to",
        "whether you're a {0..8} or a",
    ],
    entries: &[],
});
