// SPDX-License-Identifier: MIT

use super::super::engine::{Kind, RegexMatcher, RegexSpec};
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
            positive: &["## Why Caching Matters", "## Mastering Font Merging"],
            negative: &["## Cache Eviction Policy", "## Merging Two Fonts"],
        },
    },
    matcher: &MATCHER,
};

static MATCHER: RegexMatcher = RegexMatcher::new(RegexSpec {
    kind: Kind::Existence,
    ascii: false,
    ignore_case: true,
    tokens: &[
        r"^Why\s+.+\s+Matters",
        r"^Understanding\s+.+",
        r"^Demystifying\b",
        r"^Unlocking\b",
        r"^Unleashing\b",
        r"^Mastering\b",
        r"^A\s+Deep\s+Dive",
        r"^The\s+Ultimate\s+Guide",
        r"^Everything\s+You\s+Need\s+to\s+Know",
        r"^\d+\s+(?:Reasons|Ways|Tips|Things)\b",
        r"\bBest\s+Practices\b",
        r"\bKey\s+Takeaways\b",
        r"^The\s+.+\s+Behind\b",
    ],
    exceptions: &[],
    classes: &[],
});
