// SPDX-License-Identifier: MIT

use super::super::engine::{RegexMatcher, RegexSpec};
use super::super::rule::{Examples, Meta, Rule, RuleScope};
use crate::outcome::diagnostic::{Explanation, Severity};

pub(super) static RANGES: Rule = Rule {
    meta: Meta {
        name: "ranges",
        reports_as: None,
        description: "A range that `from` or `between` introduces and a hyphen joins.",
        explanation: Explanation {
            coverage: &[
                "The rule reports a range with `from` or `between` and a hyphen, such as `from 1-5`.",
                "A date, such as `from 1904-01-01`, is no finding.",
            ],
            reason: &[
                "The word and the hyphen state the range twice, and a reader cannot determine whether `between 4-7` includes 7.",
            ],
            resolution: &[
                "- Write the hyphen alone, such as `4-7`.",
                "- Write the words alone, such as `from 4 to 7`.",
            ],
        },
        message: "A range with words and a hyphen: '%s'. Write 'from X to Y', or the hyphen alone.",
        severity: Severity::Warning,
        applies_to: RuleScope::All,
        examples: Examples {
            positive: &["Use from 1-5 workers.", "The loop runs between 4 - 7 times."],
            negative: &[
                "Use 1-5 workers.",
                "Use from 1 to 5 workers.",
                "Use between 4 and 7 workers.",
                "The log starts from 1904-01-01.",
            ],
        },
    },
    matcher: &MATCHER,
};

static MATCHER: RegexMatcher = RegexMatcher::new(RegexSpec {
    reads_ascii_only: true,
    ignore_case: true,
    tokens: &[r"\b(?:from|between)\s+\d+\s*-\s*\d+(?!\d|\s*-\s*\d)"],
    exceptions: &[],
});
