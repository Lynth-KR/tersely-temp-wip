// SPDX-License-Identifier: MIT

use super::super::phrases::{Boundary, PhraseSpec, Phrases};
use super::super::rule::{Examples, Meta, Rule, RuleScope};
use crate::outcome::diagnostic::{Explanation, Severity};

pub(super) static EM_DASH: Rule = Rule {
    meta: Meta {
        name: "em-dash",
        reports_as: None,
        description: "The em dash.",
        explanation: Explanation {
            coverage: &["The rule reports an em dash."],
            reason: &[
                "An em dash usually adds a second statement to a sentence, and Tersely asks for one fact in each sentence.",
                "It is also a character outside ASCII.",
            ],
            resolution: &["Use commas, parentheses or a new sentence."],
        },
        message: "Do not use an em dash. Use commas, parentheses, or a new sentence.",
        severity: Severity::Error,
        applies_to: RuleScope::All,
        examples: Examples { positive: &["Use commas — not dashes."], negative: &["Use commas, not dashes."] },
    },
    matcher: &MATCHER,
};

static MATCHER: Phrases = Phrases::new(PhraseSpec { boundary: Boundary::Ascii, plain: &["—"], entries: &[] });
