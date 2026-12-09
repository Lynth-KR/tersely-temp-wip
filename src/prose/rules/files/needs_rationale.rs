// SPDX-License-Identifier: MIT

use super::super::definition::{Definition, Examples, Kind, Reads};
use crate::diagnostic::Severity;

pub(super) const NEEDS_RATIONALE: Definition = Definition {
    name: "NeedsRationale",
    reports_as: None,
    description: "The fixed line above code whose reason no comment gives.",
    notes: &[
        "The fixed line that `tersely-audit` puts above code whose reason no comment gives.",
        "The line stays until a comment gives the reason, so `--select NeedsRationale` lists each place that still needs one.",
    ],
    message: "The code below needs a comment that gives the reason for its implementation.",
    kind: Kind::Existence,
    level: Severity::Warning,
    reads: Reads::Default,
    ascii: true,
    ignore_case: false,
    tokens: &[
        r"THE\s+IMPLEMENTATION\s+BELOW\s+IS\s+NON-OBVIOUS\s+AND\s+NEEDS\s+A\s+COMMENT\s+EXPLAINING\s+THE\s+RATIONALE\.",
    ],
    exceptions: &[],
    classes: &[],
    examples: Examples {
        positive: &["THE IMPLEMENTATION BELOW IS NON-OBVIOUS AND NEEDS A COMMENT EXPLAINING THE RATIONALE."],
        negative: &[
            "The implementation below is non-obvious and needs a comment explaining the rationale.",
            "Most rows are short sums, so a short sum merges in place.",
        ],
    },
};
