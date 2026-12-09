// SPDX-License-Identifier: MIT

use super::super::definition::{Definition, Examples, Kind, Reads};
use crate::diagnostic::Severity;

pub(super) const RANGES: Definition = Definition {
    name: "Ranges",
    reports_as: None,
    description: "A range that `from` or `between` introduces and a hyphen joins.",
    notes: &[
        "A range with `from` or `between` and a hyphen says it twice, and a reader cannot tell whether `between 4-7` includes 7.",
        "Write the range with a hyphen alone, such as `4-7`, or with words, such as `from 4 to 7` and `between 4 and 7`.",
        "A date such as `from 1904-01-01` is no range, so this rule skips a hyphen that a third number follows.",
    ],
    message: "A range with words and a hyphen: '%s'. Write 'from X to Y', or the hyphen alone.",
    kind: Kind::Existence,
    level: Severity::Warning,
    reads: Reads::Default,
    ascii: true,
    ignore_case: true,
    tokens: &[r"\b(?:from|between)\s+\d+\s*-\s*\d+(?!\d|\s*-\s*\d)"],
    exceptions: &[],
    classes: &[],
    examples: Examples {
        positive: &["Use from 1-5 workers.", "The loop runs between 4 - 7 times."],
        negative: &[
            "Use 1-5 workers.",
            "Use from 1 to 5 workers.",
            "Use between 4 and 7 workers.",
            "The log starts from 1904-01-01.",
        ],
    },
};
