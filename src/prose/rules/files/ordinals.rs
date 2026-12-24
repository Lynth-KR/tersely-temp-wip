// SPDX-License-Identifier: MIT

use super::super::phrases::{Boundary, PhraseSpec, Phrases};
use super::super::rule::{Examples, Meta, Rule, RuleScope};
use crate::outcome::diagnostic::{Explanation, Severity};

pub(super) static ORDINALS: Rule = Rule {
    meta: Meta {
        name: "ordinals",
        reports_as: None,
        description: "`Firstly`, `secondly` or `thirdly`.",
        explanation: Explanation {
            coverage: &["The rule reports `firstly`, `secondly` and `thirdly`."],
            reason: &["`First`, `second` and `third` are adverbs already, so the suffix adds no meaning."],
            resolution: &["Write `first`, `second` or `third`."],
        },
        message: "Ordinal with a needless -ly: '%s'. Write first, second or third.",
        severity: Severity::Warning,
        applies_to: RuleScope::All,
        examples: Examples {
            positive: &["Firstly, open the file.", "Secondly, read the header and thirdly, check it."],
            negative: &["First, open the file.", "The second step reads the header.", "Then check the header third."],
        },
    },
    matcher: &MATCHER,
};

static MATCHER: Phrases =
    Phrases::new(PhraseSpec { boundary: Boundary::Ascii, plain: &["(first|second|third)ly"], entries: &[] });
