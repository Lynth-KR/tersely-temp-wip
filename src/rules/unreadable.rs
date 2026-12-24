// SPDX-License-Identifier: MIT
//! This module defines the metadata and the documentation for the `unreadable` meta rule.

use crate::outcome::diagnostic::{Explanation, RuleDoc, RuleScope};
use crate::rules::Rule;

/// This rule reports a file that the check found and then cannot read, such as a file without read permission.
/// No rule checked such a file, so the check must not pass it silently.
/// Directives never suppress this rule, because Tersely reads no directive of the file.
pub(crate) struct Unreadable;

impl Rule for Unreadable {
    fn id(&self) -> &'static str {
        "unreadable"
    }

    fn description(&self) -> &'static str {
        "A file that Tersely cannot read."
    }

    fn scope(&self) -> RuleScope {
        RuleScope::Meta
    }

    fn is_suppressible(&self) -> bool {
        false
    }

    // No text can show the fault, because the fault is the read of the file.
    fn doc(&self) -> RuleDoc {
        RuleDoc {
            file_name: "a.md",
            bad_example: String::new(),
            good_example: String::new(),
            explanation: Explanation {
                coverage: &[
                    "The rule reports a file that the check found and then cannot read, such as a file without read permission.",
                    "The check still reads the other files.",
                ],
                reason: &["No rule checked the file, so the check must not pass it as clean."],
                resolution: &[
                    "- Change the permissions of the file, so that the check can read it.",
                    "- Add the file to `exclude`.",
                ],
            },
        }
    }
}
