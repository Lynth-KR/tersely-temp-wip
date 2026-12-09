// SPDX-License-Identifier: MIT

use super::super::definition::{Definition, Examples, Kind, Reads};
use crate::diagnostic::Severity;

pub(super) const HEADERS: Definition = Definition {
    name: "Headers",
    reports_as: None,
    description: "A heading of a template.",
    notes: &["Header templating: the listicle shapes generated docs fall into."],
    message: "Templated header: '%s'. Say what the section actually covers.",
    kind: Kind::Existence,
    level: Severity::Suggestion,
    reads: Reads::Heading,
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
    examples: Examples {
        positive: &["## Why Caching Matters", "## Mastering Font Merging"],
        negative: &["## Cache Eviction Policy", "## Merging Two Fonts"],
    },
};
