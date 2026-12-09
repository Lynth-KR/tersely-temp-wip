// SPDX-License-Identifier: MIT

use super::super::phrases::{Boundary, PhraseSpec, Phrases};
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
            "`seamlessly` is a finding of `SelfPraise`, so this rule skips it.",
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
