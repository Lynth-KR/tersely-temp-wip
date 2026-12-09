// SPDX-License-Identifier: MIT

use super::super::phrases::{Boundary, PhraseSpec, Phrases};
use super::super::rule::{Examples, Meta, Reads, Rule};
use crate::diagnostic::Severity;

pub(super) static HEADERS: Rule = Rule {
    meta: Meta {
        name: "Headers",
        reports_as: None,
        description: "A heading of a template.",
        notes: &["Header templating: the listicle shapes generated docs fall into."],
        message: "Templated header: '%s'. Say what the section actually covers.",
        level: Severity::Suggestion,
        reads: Reads::Heading,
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
