// SPDX-License-Identifier: MIT

use super::super::phrases::{Boundary, Entry, PhraseSpec, Phrases};
use super::super::rule::{Examples, Meta, Reads, Rule};
use crate::diagnostic::Severity;

pub(super) static NEEDS_RATIONALE: Rule = Rule {
    meta: Meta {
        name: "NeedsRationale",
        reports_as: None,
        description: "The fixed line above code whose reason no comment gives.",
        notes: &[
            "The fixed line that `tersely-audit` puts above code whose reason no comment gives.",
            "The line stays until a comment gives the reason, so `--select NeedsRationale` lists each place that still needs one.",
        ],
        message: "The code below needs a comment that gives the reason for its implementation.",
        level: Severity::Warning,
        reads: Reads::Default,
        examples: Examples {
            positive: &["THE IMPLEMENTATION BELOW IS NON-OBVIOUS AND NEEDS A COMMENT EXPLAINING THE RATIONALE."],
            negative: &[
                "The implementation below is non-obvious and needs a comment explaining the rationale.",
                "Most rows are short sums, so a short sum merges in place.",
            ],
        },
    },
    matcher: &MATCHER,
};

static MATCHER: Phrases = Phrases::new(PhraseSpec {
    boundary: Boundary::Ascii,
    plain: &[],
    entries: &[Entry::new("THE IMPLEMENTATION BELOW IS NON-OBVIOUS AND NEEDS A COMMENT EXPLAINING THE RATIONALE.")
        .exact_case()],
});
