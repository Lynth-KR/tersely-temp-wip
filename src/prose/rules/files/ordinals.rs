// SPDX-License-Identifier: MIT

use super::super::definition::{Definition, Examples, Kind, Reads};
use crate::diagnostic::Severity;

pub(super) const ORDINALS: Definition = Definition {
    name: "Ordinals",
    reports_as: None,
    description: "Firstly, secondly or thirdly.",
    notes: &[
        "`First`, `second` and `third` are adverbs already, so the suffix of `firstly`, `secondly` and `thirdly` adds no meaning.",
        "Write `first`, `second` and `third`.",
    ],
    message: "Ordinal with a needless -ly: '%s'. Write first, second or third.",
    kind: Kind::Existence,
    level: Severity::Warning,
    reads: Reads::Default,
    ascii: true,
    ignore_case: true,
    tokens: &[r"\b(?:first|second|third)ly\b"],
    exceptions: &[],
    classes: &[],
    examples: Examples {
        positive: &["Firstly, open the file.", "Secondly, read the header and thirdly, check it."],
        negative: &["First, open the file.", "The second step reads the header.", "Then check the header third."],
    },
};
