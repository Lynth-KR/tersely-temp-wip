// SPDX-License-Identifier: MIT

use super::super::definition::{Definition, Examples, Kind, Reads};
use crate::diagnostic::Severity;

pub(super) const CONTRACTIONS: Definition = Definition {
    name: "Contractions",
    reports_as: None,
    description: "A contraction.",
    notes: &[
        "Do not use contractions, because non-native readers parse expanded forms reliably.",
        "A possessive 's (such as `recipe's`) is excluded.",
        "Only the 's contractions of pronouns and `let's` match.",
    ],
    message: "Expand the contraction '%s'.",
    kind: Kind::Existence,
    level: Severity::Error,
    reads: Reads::Default,
    ascii: false,
    ignore_case: true,
    tokens: &[
        r"\b\w+n['’]t\b",
        r"\b\w+['’](?:re|ve|ll|d)\b",
        r"\b(?:it|that|there|here|what|who|he|she|let)['’]s\b",
        r"\b(?:I|you|we|they)['’](?:m|re|ve|ll|d)\b",
    ],
    exceptions: &[],
    classes: &[],
    examples: Examples {
        positive: &["Do not assume it's empty.", "We'll skip files that don't match."],
        negative: &["Check the recipe's output and the user's font.", "Do not assume it is empty."],
    },
};
