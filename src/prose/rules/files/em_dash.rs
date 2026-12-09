// SPDX-License-Identifier: MIT

use super::super::definition::{Definition, Examples, Kind, Reads};
use crate::diagnostic::Severity;

pub(super) const EM_DASH: Definition = Definition {
    name: "EmDash",
    reports_as: None,
    description: "The em dash.",
    notes: &["Use commas, parentheses, or a new sentence instead of em dashes."],
    message: "Do not use an em dash. Use commas, parentheses, or a new sentence.",
    kind: Kind::Existence,
    level: Severity::Error,
    reads: Reads::Default,
    ascii: false,
    ignore_case: false,
    tokens: &[r"—"],
    exceptions: &[],
    classes: &[],
    examples: Examples { positive: &["Use commas — not dashes."], negative: &["Use commas, not dashes."] },
};
