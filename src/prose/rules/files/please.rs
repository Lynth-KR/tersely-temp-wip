// SPDX-License-Identifier: MIT

use super::super::definition::{Definition, Examples, Kind, Reads};
use crate::diagnostic::Severity;

pub(super) const PLEASE: Definition = Definition {
    name: "Please",
    reports_as: None,
    description: "A courtesy word: please or congratulations.",
    notes: &[
        "A comment states a fact or an instruction, so a courtesy word adds nothing to it.",
        "Write the instruction itself, such as `Use X instead.` in place of `Please use X instead.`",
        "`Please note` is a finding of `Ceremony`, so this rule skips it.",
    ],
    message: "Courtesy word: '%s'. Cut it and write the instruction.",
    kind: Kind::Existence,
    level: Severity::Warning,
    reads: Reads::Default,
    ascii: true,
    ignore_case: true,
    tokens: &[r"\b(?:please(?!\s+note\b)|congratulations)\b"],
    exceptions: &[],
    classes: &[],
    examples: Examples {
        positive: &["Please do not call this twice.", "Congratulations, the build passed."],
        negative: &["Do not call this twice.", "The build passed.", "Please note that the cache is cold."],
    },
};
