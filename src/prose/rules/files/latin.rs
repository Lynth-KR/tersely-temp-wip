// SPDX-License-Identifier: MIT

use super::super::definition::{Definition, Examples, Kind, Reads};
use crate::diagnostic::Severity;

pub(super) const LATIN: Definition = Definition {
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
    kind: Kind::Existence,
    level: Severity::Suggestion,
    reads: Reads::Default,
    ascii: true,
    ignore_case: false,
    tokens: &[r"\b[Vv]iz\.", r"\b[Ee]rgo\b", r"\b[Aa]\.k\.a\b", r"\b[Aa]pprox\."],
    exceptions: &[],
    classes: &[],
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
};
