// SPDX-License-Identifier: MIT

use super::super::phrases::{Boundary, Entry, PhraseSpec, Phrases};
use super::super::rule::{Examples, Meta, Reads, Rule};
use crate::diagnostic::Severity;

pub(super) static SELF_PRAISE: Rule = Rule {
    meta: Meta {
        name: "SelfPraise",
        reports_as: None,
        description: "A comment that rates the code.",
        notes: &[
            "Comments that rate the code instead of explaining it.",
            "Phrases such as `This ensures correctness`, `for better readability`, and `handles this gracefully` assert a virtue.",
            "The reader cannot check this virtue, and the compiler does not enforce it.",
            "Instead, say what breaks without the line.",
            "`Best Practices` in a heading is a finding of `Headers`, so this rule skips it there.",
        ],
        message: "Self-praise: '%s'. Delete the praise, or state what breaks without it if the code shows it.",
        level: Severity::Error,
        reads: Reads::Default,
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
