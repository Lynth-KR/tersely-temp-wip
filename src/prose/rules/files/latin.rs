// SPDX-License-Identifier: MIT

use super::super::phrases::{Boundary, Entry, PhraseSpec, Phrases};
use super::super::rule::{Examples, Meta, Rule, RuleScope};
use crate::outcome::diagnostic::{Explanation, Severity};

pub(super) static LATIN: Rule = Rule {
    meta: Meta {
        name: "latin",
        reports_as: None,
        description: "A Latin word or a short form that English writes in full: `viz.`, `ergo`, `a.k.a` and `approx.`.",
        explanation: Explanation {
            coverage: &[
                "The rule reports `viz.`, `ergo`, `a.k.a` and `approx.`.",
                "It reads the case, so the name `ERGO` of a project is no finding.",
                "`ambiguity` reports `e.g.` and `i.e.`, so this rule skips them.",
            ],
            reason: &["A reader who does not know the short form must search for its meaning."],
            resolution: &[
                "- For `viz.`, write `namely`.",
                "- For `ergo`, write `so` or `therefore`.",
                "- For `a.k.a`, write `also known as`.",
                "- For `approx.`, write `about`.",
            ],
        },
        message: "Latin or short form: '%s'. Write it in English, such as 'namely', 'so', 'also known as' or 'about'.",
        severity: Severity::Suggestion,
        applies_to: RuleScope::All,
        examples: Examples {
            positive: &[
                "The cache is full, viz. the buffer.",
                "Ergo, we add 8 to the offset.",
                "The value is a.k.a. the key.",
            ],
            negative: &[
                "The cache is full, that is, the buffer.",
                "The presolve of the restart takes long (ERGO-Code/HiGHS#3771).",
                "The value is about 8.",
            ],
        },
    },
    matcher: &MATCHER,
};

static MATCHER: Phrases = Phrases::new(PhraseSpec {
    boundary: Boundary::Ascii,
    plain: &[],
    entries: &[
        Entry::new("(v|V)iz.").exact_case(),
        Entry::new("(e|E)rgo").exact_case(),
        Entry::new("(a|A).k.a").exact_case(),
        Entry::new("(a|A)pprox.").exact_case(),
    ],
});
