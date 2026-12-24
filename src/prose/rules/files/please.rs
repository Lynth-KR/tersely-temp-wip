// SPDX-License-Identifier: MIT

use super::super::phrases::{Boundary, Entry, PhraseSpec, Phrases};
use super::super::rule::{Examples, Meta, Rule, RuleScope};
use crate::outcome::diagnostic::{Explanation, Severity};

pub(super) static PLEASE: Rule = Rule {
    meta: Meta {
        name: "please",
        reports_as: None,
        description: "A courtesy word: `please` or `congratulations`.",
        explanation: Explanation {
            coverage: &[
                "The rule reports `please` and `congratulations`.",
                "`ceremony` reports `Please note`, so this rule skips it.",
            ],
            reason: &["A comment states a fact or an instruction, so a courtesy word adds nothing to it."],
            resolution: &[
                "- Write the instruction itself, such as `Use X instead.` in place of `Please use X instead.`.",
                "- Delete `congratulations`.",
            ],
        },
        message: "Courtesy word: '%s'. Cut it and write the instruction.",
        severity: Severity::Warning,
        applies_to: RuleScope::All,
        examples: Examples {
            positive: &["Please do not call this twice.", "Congratulations, the build passed."],
            negative: &["Do not call this twice.", "The build passed.", "Please note that the cache is cold."],
        },
    },
    matcher: &MATCHER,
};

static MATCHER: Phrases = Phrases::new(PhraseSpec {
    boundary: Boundary::Ascii,
    plain: &["congratulations"],
    entries: &[Entry::new("please").not_before(&["note"])],
});
