// SPDX-License-Identifier: MIT

use super::super::engine::{Kind, RegexMatcher, RegexSpec};
use super::super::rule::{Examples, Meta, Reads, Rule};
use crate::diagnostic::Severity;

pub(super) static PLEASE: Rule = Rule {
    meta: Meta {
        name: "Please",
        reports_as: None,
        description: "A courtesy word: please or congratulations.",
        notes: &[
            "A comment states a fact or an instruction, so a courtesy word adds nothing to it.",
            "Write the instruction itself, such as `Use X instead.` in place of `Please use X instead.`",
            "`Please note` is a finding of `Ceremony`, so this rule skips it.",
        ],
        message: "Courtesy word: '%s'. Cut it and write the instruction.",
        level: Severity::Warning,
        reads: Reads::Default,
        examples: Examples {
            positive: &["Please do not call this twice.", "Congratulations, the build passed."],
            negative: &["Do not call this twice.", "The build passed.", "Please note that the cache is cold."],
        },
    },
    matcher: &MATCHER,
};

static MATCHER: RegexMatcher = RegexMatcher::new(RegexSpec {
    kind: Kind::Existence,
    ascii: true,
    ignore_case: true,
    tokens: &[r"\b(?:please(?!\s+note\b)|congratulations)\b"],
    exceptions: &[],
    classes: &[],
});
