// SPDX-License-Identifier: MIT

use super::super::phrases::{Boundary, PhraseSpec, Phrases};
use super::super::rule::{Examples, Meta, Rule, RuleScope};
use crate::outcome::diagnostic::{Explanation, Severity};

pub(super) static HEADERS: Rule = Rule {
    meta: Meta {
        name: "headers",
        reports_as: None,
        description: "A heading of a template.",
        explanation: Explanation {
            coverage: &[
                "The rule reports a heading of a template, such as `Understanding ...`, `Why ... Matters`, `Key Takeaways` or `Best Practices`.",
            ],
            reason: &[
                "Generated documents often use such headings, and the heading does not say what its section contains.",
            ],
            resolution: &["State what the section covers."],
        },
        message: "Templated header: '%s'. Say what the section actually covers.",
        severity: Severity::Suggestion,
        applies_to: RuleScope::Heading,
        examples: Examples {
            positive: &["## Why Caching Matters", "## Mastering Font Merging", "## Best Practices"],
            negative: &["## Cache Eviction Policy", "## Merging Two Fonts"],
        },
    },
    matcher: &MATCHER,
};

static MATCHER: Phrases = Phrases::new(PhraseSpec {
    boundary: Boundary::Unicode,
    plain: &[
        "^why {1..} matters",
        "^understanding {1..}",
        "^demystifying",
        "^unlocking",
        "^unleashing",
        "^mastering",
        "^a deep dive",
        "^the ultimate guide",
        "^everything you need to know",
        "^{#} (reasons|ways|tips|things)",
        "best practices",
        "key takeaways",
        "^the {1..} behind",
    ],
    entries: &[],
});
