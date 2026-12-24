// SPDX-License-Identifier: MIT

use super::super::phrases::{Boundary, Entry, PhraseSpec, Phrases};
use super::super::rule::{Examples, Meta, Rule, RuleScope};
use crate::outcome::diagnostic::{Explanation, Severity};

pub(super) static NEEDS_RATIONALE: Rule = Rule {
    meta: Meta {
        name: "needs-rationale",
        reports_as: None,
        description: "The fixed line above code whose reason no comment states.",
        explanation: Explanation {
            coverage: &[
                "The rule reports one fixed line in capitals, which says that the implementation below it needs a comment with its rationale.",
                "The skills `tersely-audit` and `tersely-review` write that line above code whose reason no comment states.",
                "A line break between its words does not hide it.",
            ],
            reason: &[
                "The line marks code whose reason no comment states yet.",
                "It stays until a comment states the reason or a person asks for its deletion.",
                "So `tersely check --select needs-rationale --min-severity warning` lists each place that remains.",
                "A configuration that ignores the text or lowers the severity of the rule hides the line from that list.",
            ],
            resolution: &[
                "- Replace the line with a comment that states the reason.",
                "- If you do not know the reason, search for it with the skill `tersely-find-rationale`, which reads the code, its tests and its commits.",
            ],
        },
        message: "The code below needs a comment that states the reason for its implementation.",
        severity: Severity::Warning,
        applies_to: RuleScope::All,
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
