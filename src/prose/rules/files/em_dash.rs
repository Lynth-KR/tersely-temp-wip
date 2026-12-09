// SPDX-License-Identifier: MIT

use super::super::phrases::{Boundary, PhraseSpec, Phrases};
use super::super::rule::{Examples, Meta, Reads, Rule};
use crate::diagnostic::Severity;

pub(super) static EM_DASH: Rule = Rule {
    meta: Meta {
        name: "EmDash",
        reports_as: None,
        description: "The em dash.",
        notes: &["Use commas, parentheses, or a new sentence instead of em dashes."],
        message: "Do not use an em dash. Use commas, parentheses, or a new sentence.",
        level: Severity::Error,
        reads: Reads::Default,
        examples: Examples { positive: &["Use commas — not dashes."], negative: &["Use commas, not dashes."] },
    },
    matcher: &MATCHER,
};

static MATCHER: Phrases = Phrases::new(PhraseSpec { boundary: Boundary::Ascii, plain: &["—"], entries: &[] });
