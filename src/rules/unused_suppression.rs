// SPDX-License-Identifier: MIT
//! This module defines the metadata and the documentation for the `unused-suppression` meta rule.

use crate::outcome::diagnostic::{Explanation, RuleDoc, RuleScope, Severity};
use crate::rules::Rule;

/// This rule reports rules named in a directive of Tersely that matched no finding.
pub(crate) struct UnusedSuppression;

impl Rule for UnusedSuppression {
    fn id(&self) -> &'static str {
        "unused-suppression"
    }

    fn description(&self) -> &'static str {
        "A rule in a Tersely directive that suppresses no finding."
    }

    fn default_severity(&self) -> Severity {
        Severity::Warning
    }

    fn scope(&self) -> RuleScope {
        RuleScope::Meta
    }

    fn doc(&self) -> RuleDoc {
        RuleDoc {
            file_name: "a.py",
            bad_example: "# tersely-ignore-next-line[modals]: the line quotes a style guide.\n# You can stop.\n"
                .to_string(),
            good_example: "# You can stop.\n".to_string(),
            explanation: Explanation {
                coverage: &[
                    "The rule reports a rule in a directive of Tersely that suppresses no finding.",
                    "It also reports a `tersely-not` that disables no judgment.",
                ],
                reason: &["Such a directive hides the next error of the rule at its place."],
                resolution: &[
                    "- Delete the directive, and also its `tersely-on` if it has one.",
                    "- If the directive names several rules, delete the rules that suppress nothing.",
                ],
            },
        }
    }
}
