// SPDX-License-Identifier: MIT

use super::super::phrases::{Boundary, PhraseSpec, Phrases};
use super::super::rule::{Examples, Meta, Rule, RuleScope};
use crate::outcome::diagnostic::{Explanation, Severity};

pub(super) static ANTHROPOMORPHISM: Rule = Rule {
    meta: Meta {
        name: "anthropomorphism",
        reports_as: None,
        description: "A phrase that describes code as a person, such as `wants to`.",
        explanation: Explanation {
            coverage: &[
                "The rule reports a phrase that attributes an intention or knowledge to code, such as `wants to`, `knows about` and `is responsible for`.",
                "The rule cannot distinguish code from a person, so its severity is `suggestion`.",
            ],
            reason: &[
                "Such a phrase hides the behavior, and a reader cannot predict from it what the code does.",
                "For example, `The parser wants a trailing newline` does not say that the parser reports an error without one.",
            ],
            resolution: &[
                "- State what the code does.",
                "- If the caller must do something, state what the caller must do.",
                "- If the subject is a person, retain the phrase.",
            ],
        },
        message: "'%s' can describe code as a person. State what the code does, or what its caller must do. If the subject is a person, retain the phrase.",
        severity: Severity::Suggestion,
        applies_to: RuleScope::All,
        examples: Examples {
            positive: &[
                "The parser wants a trailing newline.",
                "This module is responsible for glyph layout.",
                "The solver doesn't like empty input.",
                "The solver does not like empty input.",
            ],
            negative: &["The parser fails without a trailing newline.", "This module computes glyph layout."],
        },
    },
    matcher: &MATCHER,
};

static MATCHER: Phrases = Phrases::new(PhraseSpec {
    boundary: Boundary::Unicode,
    plain: &[
        "(knows|know) (about|how to)",
        "is aware of",
        "(wants|prefers|expects|likes) (a|an|the|to)",
        "(decides|chooses) to",
        "is happy to",
        "will complain",
        "does(n't| not) like",
        "cares about",
        "is responsible for",
    ],
    entries: &[],
});
