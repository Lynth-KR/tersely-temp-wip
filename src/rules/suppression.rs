// SPDX-License-Identifier: MIT
//! This module defines the metadata and the documentation for the `Suppression` meta rule.

use crate::diagnostic::{ProseNeed, RuleDoc, RuleScope};
use crate::rules::Rule;

/// This rule reports invalid `tersely:` directives.
/// Directives never suppress this rule.
pub(crate) struct Suppression;

impl Rule for Suppression {
    fn id(&self) -> &'static str {
        "Suppression"
    }

    fn description(&self) -> &'static str {
        "An invalid Tersely directive. A finding of this rule cannot be suppressed."
    }

    fn scope(&self) -> RuleScope {
        RuleScope::Meta
    }

    fn prose_need(&self) -> ProseNeed {
        ProseNeed::Never
    }

    fn suppressible(&self) -> bool {
        false
    }

    fn doc(&self) -> RuleDoc {
        RuleDoc {
            name: "a.py",
            bad: "# tersely: ignore-next-line[Modals]\n# You may go.\n".to_string(),
            good: "# tersely: ignore-next-line[Modals] the line quotes a style guide\n# You may go.\n".to_string(),
            remedy: "Name the rules in brackets, and give a reason of at least three words.",
        }
    }
}
