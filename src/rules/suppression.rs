// SPDX-License-Identifier: MIT
//! This module defines the metadata and the documentation for the `suppression` meta rule.

use crate::outcome::diagnostic::{Explanation, RuleDoc, RuleScope};
use crate::rules::Rule;

/// This rule reports invalid directives of Tersely, such as `tersely-off[modals]` without a reason.
/// Directives never suppress this rule.
pub(crate) struct Suppression;

impl Rule for Suppression {
    fn id(&self) -> &'static str {
        "suppression"
    }

    fn description(&self) -> &'static str {
        "An invalid directive of Tersely."
    }

    fn scope(&self) -> RuleScope {
        RuleScope::Meta
    }

    fn is_suppressible(&self) -> bool {
        false
    }

    fn doc(&self) -> RuleDoc {
        RuleDoc {
            file_name: "a.py",
            bad_example: "# tersely-ignore-next-line[modals]\n# You may stop.\n".to_string(),
            good_example: "# tersely-ignore-next-line[modals]: the line quotes a style guide.\n# You may stop.\n"
                .to_string(),
            explanation: Explanation {
                coverage: &[
                    "The rule reports an invalid directive of Tersely, such as these:",
                    "",
                    "- A directive without a reason, or with a reason of fewer than three words",
                    "- A directive with an unknown rule, or with a rule that nothing can suppress",
                    "- A `tersely-off` or a `tersely-not` without a `tersely-on` after it, and a `tersely-on` without one of them before it",
                    "- A `tersely-on` with a rule list or a reason",
                    "- A `tersely-not` with a rule other than `aligned`, `banner` or `code-like-comment`",
                ],
                reason: &[
                    "An invalid directive suppresses no finding, although its author expects that it does.",
                    "But an invalid `tersely-not` can still disable its judgments.",
                ],
                resolution: &[
                    "- Name the rules in brackets, and state a reason of at least three words after a colon.",
                    "- Name a rule by its ID, as `tersely rules` prints it.",
                    "- Write `tersely-on` alone, after the text that `tersely-off` or `tersely-not` opens.",
                ],
            },
        }
    }
}
