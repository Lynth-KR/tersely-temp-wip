// SPDX-License-Identifier: MIT

use super::super::phrases::{Boundary, PhraseSpec, Phrases};
use super::super::rule::{Examples, Meta, Reads, Rule};
use crate::diagnostic::Severity;

pub(super) static ORDINALS: Rule = Rule {
    meta: Meta {
        name: "Ordinals",
        reports_as: None,
        description: "Firstly, secondly or thirdly.",
        notes: &[
            "`First`, `second` and `third` are adverbs already, so the suffix of `firstly`, `secondly` and `thirdly` adds no meaning.",
            "Write `first`, `second` and `third`.",
        ],
        message: "Ordinal with a needless -ly: '%s'. Write first, second or third.",
        level: Severity::Warning,
        reads: Reads::Default,
        examples: Examples {
            positive: &["Firstly, open the file.", "Secondly, read the header and thirdly, check it."],
            negative: &["First, open the file.", "The second step reads the header.", "Then check the header third."],
        },
    },
    matcher: &MATCHER,
};

static MATCHER: Phrases =
    Phrases::new(PhraseSpec { boundary: Boundary::Ascii, plain: &["(first|second|third)ly"], entries: &[] });
