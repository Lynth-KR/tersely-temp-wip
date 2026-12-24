// SPDX-License-Identifier: MIT

use super::super::engine::{RegexMatcher, RegexSpec};
use super::super::rule::{Examples, Meta, Rule, RuleScope};
use crate::outcome::diagnostic::{Explanation, Severity};

pub(super) static CONTRACTIONS: Rule = Rule {
    meta: Meta {
        name: "contractions",
        reports_as: None,
        description: "A contraction.",
        explanation: Explanation {
            coverage: &[
                "The rule reports a contraction, such as `don't`, `it's` or `we're`.",
                "A possessive, such as `the recipe's name`, is no finding.",
                "Before `'s`, the rule reads only `it`, `that`, `there`, `here`, `what`, `who`, `he`, `she` and `let`.",
                "So `where's` is no finding.",
            ],
            reason: &[
                "A reader whose first language is not English reads the full form with less doubt.",
                "ASD-STE100 (Simplified Technical English), Issue 9, excludes contractions too (rule 4.2).",
            ],
            resolution: &[
                "Write the full form, such as `do not` or `it is`.",
                "If the full form contains a modal verb such as `should`, `modals` reports it.",
            ],
        },
        message: "Expand the contraction '%s'.",
        severity: Severity::Error,
        applies_to: RuleScope::All,
        examples: Examples {
            positive: &["Do not assume it's empty.", "We'll skip files that don't match."],
            negative: &["Check the recipe's output and the user's font.", "Do not assume it is empty."],
        },
    },
    matcher: &MATCHER,
};

static MATCHER: RegexMatcher = RegexMatcher::new(RegexSpec {
    reads_ascii_only: false,
    ignore_case: true,
    tokens: &[
        r"\b\w+n['’]t\b",
        r"\b\w+['’](?:re|ve|ll|d)\b",
        r"\b(?:it|that|there|here|what|who|he|she|let)['’]s\b",
        r"\b(?:I|you|we|they)['’](?:m|re|ve|ll|d)\b",
    ],
    exceptions: &[],
});
