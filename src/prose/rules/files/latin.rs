// SPDX-License-Identifier: MIT

use super::super::phrases::{Boundary, Entry, PhraseSpec, Phrases};
use super::super::rule::{Examples, Meta, Reads, Rule};
use crate::diagnostic::Severity;

pub(super) static LATIN: Rule = Rule {
    meta: Meta {
        name: "Latin",
        reports_as: None,
        description: "A Latin word or a short form that English spells out: viz., ergo, a.k.a and approx.",
        notes: &[
            "A reader who does not know the Latin word or the short form has to look it up, and the English word costs no more space.",
            "Write `namely` for `viz.`, `so` or `therefore` for `ergo`, `also known as` for `a.k.a`, and `about` for `approx.`.",
            "The rule reads the case, so the name `ERGO` of a project is no finding.",
            "`e.g.` and `i.e.` are findings of `Ambiguity`, so this rule skips them.",
        ],
        message: "Latin or short form: '%s'. Write it in English, such as 'namely', 'so', 'also known as' or 'about'.",
        level: Severity::Suggestion,
        reads: Reads::Default,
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
