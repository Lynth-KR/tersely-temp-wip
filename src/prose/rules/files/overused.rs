// SPDX-License-Identifier: MIT

use super::super::phrases::{Boundary, PhraseSpec, Phrases};
use super::super::rule::{Examples, Meta, Rule, RuleScope};
use crate::outcome::diagnostic::{Explanation, Severity};

pub(super) static OVERUSED: Rule = Rule {
    meta: Meta {
        name: "overused",
        reports_as: None,
        description: "A word that generated text overuses.",
        explanation: Explanation {
            coverage: &[
                "The rule reports a word that generated text overuses, such as `robust`, `comprehensive` or `leverage`.",
                "One of these words can be exactly right in a sentence, so the severity is `suggestion`.",
                "`self-praise` reports `seamlessly`, so this rule skips it.",
            ],
            reason: &[
                "The word is correct English, but generated text uses it far more often than other text.",
                "One finding means little, and many findings in one text mean more.",
            ],
            resolution: &[
                "- Use a plain word that says what it means, such as `use` for `utilize`.",
                "- Delete the word if the sentence has the same meaning without it.",
                "- If the word is the exact term, retain it.",
            ],
        },
        message: "Overused word: '%s'. Use a plain word that says what it means, or cut it.",
        severity: Severity::Suggestion,
        applies_to: RuleScope::All,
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

static MATCHER: Phrases = Phrases::new(PhraseSpec {
    boundary: Boundary::Ascii,
    plain: &[
        "robust",
        "seamless",
        "holistic(ally|)",
        "myriad",
        "plethora",
        "cutting(-| )edge",
        "state(-| )of(-| )the(-| )art",
        "comprehensive(ly|)",
        "meticulous(ly|)",
        "profound(ly|)",
        "transformative",
        "unprecedented",
        "intricate(ly|)",
        "multifaceted",
        "nuanced",
        "pivotal",
        "crucial(ly|)",
        "vital(ly|)",
        "elevat(e|es|ed|ing)",
        "empower(s|ed|ing|)",
        "foster(s|ed|ing|)",
        "facilitat(e|es|ed|ing)",
        "underscor(ed|ing)",
        "underscore(s|) (the|this|that|a|an|how|why)",
        "leverag(e|es|ed|ing)",
        "utiliz(e|es|ed|ing|ation)",
        "showcas(e|es|ed|ing)",
        "spearhead(s|ed|ing|)",
        "streamlin(e|es|ed|ing)",
        "bolster(s|ed|ing|)",
        "garner(s|ed|ing|)",
        "glean(s|ed|ing|)",
        "a wealth of",
        "plays a (key|crucial|vital|pivotal|critical) role",
        "serves as a",
        "stands as a",
        "in the world of",
    ],
    entries: &[],
});
