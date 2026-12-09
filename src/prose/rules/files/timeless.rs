// SPDX-License-Identifier: MIT

use super::super::definition::{Definition, Examples, Kind, Reads};
use crate::diagnostic::Severity;

pub(super) const TIMELESS: Definition = Definition {
    name: "Timeless",
    reports_as: None,
    description: "A word that dates the text: currently, latest or soon.",
    notes: &[
        "`currently`, `latest` and `soon` go stale when the code changes, and a reader cannot tell from when or until when they hold.",
        "State the version, such as `since 1.2` or `before 2.0`, or cut the word.",
        "The level is `suggestion` on purpose, because `currently` also names the present state of a value, such as `the buffer that is currently open`, and that use is right.",
        "`as soon as` is no finding, because it names an order and no date.",
    ],
    message: "Time-based word: '%s'. State the version, or cut it.",
    kind: Kind::Existence,
    level: Severity::Suggestion,
    reads: Reads::Default,
    ascii: true,
    ignore_case: true,
    tokens: &[r"\b(?:currently|latest)\b", r"(?<!\bas\s)\bsoon\b"],
    exceptions: &[],
    classes: &[],
    examples: Examples {
        positive: &["The parser currently ignores tabs.", "Use the latest release.", "The flag goes away soon."],
        negative: &[
            "The parser ignores tabs since 1.2.",
            "Use the release 1.4.",
            "Stop as soon as the buffer is full.",
        ],
    },
};
