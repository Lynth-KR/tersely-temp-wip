// SPDX-License-Identifier: MIT

use super::super::phrases::{Boundary, Entry, PhraseSpec, Phrases};
use super::super::rule::{Examples, Meta, Rule, RuleScope};
use crate::outcome::diagnostic::{Explanation, Severity};

pub(super) static SELF_PRAISE: Rule = Rule {
    meta: Meta {
        name: "self-praise",
        reports_as: None,
        description: "A comment that rates the code.",
        explanation: Explanation {
            coverage: &[
                "The rule reports a phrase that rates the code, such as `for better readability`, `gracefully` and `This ensures that`.",
                "`headers` reports `Best Practices` in a heading, so this rule skips it there.",
            ],
            reason: &["A reader cannot check a rating against the code, and no compiler enforces it."],
            resolution: &[
                "- State what the code does or prevents.",
                "- State why the choice is right.",
                "- If the text already states it, delete the phrase.",
            ],
        },
        message: "'%s' names no behavior that a reader can check. State what the code does or prevents, or why the choice is right, if the code shows it. If the text already states it, delete the phrase.",
        severity: Severity::Error,
        applies_to: RuleScope::All,
        examples: Examples {
            positive: &["Split this helper for better readability.", "Handle missing keys gracefully."],
            negative: &["Return an error when a key is missing.", "## Best Practices"],
        },
    },
    matcher: &MATCHER,
};

static MATCHER: Phrases = Phrases::new(PhraseSpec {
    boundary: Boundary::Ascii,
    plain: &[
        "for (better |)readability",
        "for clarity",
        "more maintainable",
        "cleaner and more",
        "(gracefully|elegantly|seamlessly|robustly)",
        "this ensures that",
        "ensur(es|ing) correctness",
        "(properly|correctly) handle(s|)",
        "handle(s|) (this|it|the case) gracefully",
        "makes the code (more|easier)",
        "is the (cleanest|simplest|most elegant) way",
        "best practice",
    ],
    entries: &[Entry::new("best practices").not_in_heading()],
});
