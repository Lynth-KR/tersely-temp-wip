// SPDX-License-Identifier: MIT
//! This module defines the metadata and the documentation for the `UnusedSuppression` meta rule.

use crate::diagnostic::{ProseNeed, RuleDoc, RuleScope, Severity};
use crate::rules::Rule;

/// This rule reports rules named in a `tersely:` directive that matched no finding.
pub(crate) struct UnusedSuppression;

impl Rule for UnusedSuppression {
    fn id(&self) -> &'static str {
        "UnusedSuppression"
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

    fn prose_need(&self) -> ProseNeed {
        ProseNeed::Never
    }

    fn doc(&self) -> RuleDoc {
        RuleDoc {
            name: "a.py",
            bad: "# tersely: ignore-next-line[Modals] the line quotes a style guide\n# You can go.\n".to_string(),
            good: "# You can go.\n".to_string(),
            remedy: "Delete the directive, or the rules of it that suppress nothing.",
        }
    }
}
