// SPDX-License-Identifier: MIT

use super::super::phrases::{Boundary, Entry, PhraseSpec, Phrases};
use super::super::rule::{Examples, Meta, Rule, RuleScope};
use crate::outcome::diagnostic::{Explanation, Severity};

pub(super) static TIMELESS: Rule = Rule {
    meta: Meta {
        name: "timeless",
        reports_as: None,
        description: "A word that dates the text: `currently` or `soon`.",
        explanation: Explanation {
            coverage: &[
                "The rule reports `currently` and `soon`.",
                "`currently` is correct for the state of a value at run time, such as `the buffer that is currently open`.",
                "The rule cannot distinguish that use, so its severity is `suggestion`.",
                "`as soon as` is no finding, because it names an order and no date.",
                "`latest` is no finding, because it usually names the newest of several values.",
            ],
            reason: &[
                "Such a word becomes outdated when the code changes, and a reader cannot determine until when the claim is true.",
            ],
            resolution: &[
                "- Delete the word if the sentence is true without it.",
                "- State the version, such as `since 1.2` or `before 2.0`.",
                "- State the condition that limits the claim.",
                "- If `currently` names the state of a value at run time, retain it.",
            ],
        },
        message: "'%s' can date the text. Delete it if the sentence is true without it. Otherwise state the version or the condition that limits the claim.",
        severity: Severity::Suggestion,
        applies_to: RuleScope::All,
        examples: Examples {
            positive: &["The parser currently ignores tabs.", "The flag goes away soon."],
            negative: &[
                "The parser ignores tabs since 1.2.",
                "The command selects the latest patch release.",
                "Stop as soon as the buffer is full.",
            ],
        },
    },
    matcher: &MATCHER,
};

static MATCHER: Phrases = Phrases::new(PhraseSpec {
    boundary: Boundary::Ascii,
    plain: &["currently"],
    entries: &[Entry::new("soon").not_after(&["as"])],
});
