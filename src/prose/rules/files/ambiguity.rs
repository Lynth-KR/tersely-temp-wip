// SPDX-License-Identifier: MIT

use super::super::phrases::{Boundary, Entry, PhraseSpec, Phrases};
use super::super::rule::{Examples, Meta, Rule, RuleScope};
use crate::outcome::diagnostic::{Explanation, Severity};

pub(super) static AMBIGUITY: Rule = Rule {
    meta: Meta {
        name: "ambiguity",
        reports_as: None,
        description: "A short form that leaves its meaning to the reader, such as `and/or`, `etc.` or `e.g.`.",
        explanation: Explanation {
            coverage: &[
                "The rule reports `and/or`, `etc.`, `e.g.`, `i.e.`, `and so on`, and phrases such as `if necessary` and `as required`.",
                "A path with a slash, such as `src/engine/main.rs`, is no finding.",
                "`empty-qualifiers` reports `if applicable`, so this rule skips it.",
            ],
            reason: &[
                "Such a short form leaves its meaning to the reader: which alternatives, which items or which condition.",
            ],
            resolution: &[
                "- For `and/or`, name the alternatives, such as `a font, a recipe or both`.",
                "- For `etc.` and `and so on`, name the remaining items, or introduce the list with `such as`.",
                "- For `e.g.`, write `for example` or `such as`, and for `i.e.`, write `that is`.",
                "- For `if necessary`, state the condition.",
                "- If the code does not show the meaning, ask for it.",
            ],
        },
        message: "State in full what '%s' means, such as the alternatives, the items, the condition or `for example`. Ask for the meaning if the code does not show it.",
        severity: Severity::Error,
        applies_to: RuleScope::All,
        examples: Examples {
            positive: &[
                "Pass a font and/or a recipe.",
                "Check the headers, tables, etc.",
                "Check the headers, etcetera.",
                "Pass a font and / or a recipe.",
            ],
            negative: &[
                "Edit src/engine/main.rs first.",
                "Read docs/dev/writing.md before committing.",
                "Read /etc/hosts before connecting.",
                "Skip the check if applicable.",
                "Start etcd before the test.",
            ],
        },
    },
    matcher: &MATCHER,
};

static MATCHER: Phrases = Phrases::new(PhraseSpec {
    boundary: Boundary::Unicode,
    plain: &[
        "and(| )/(| )or",
        "e.g.",
        "etcetera",
        "i.e.",
        "and so (on|forth)",
        "as (required|necessary|applicable)",
        "if (required|necessary)",
    ],
    entries: &[
        Entry::new("etc.").not_after(&["/"]).not_before(&["/"]),
        Entry::new("etc").not_after(&["/"]).not_before(&["/"]),
    ],
});
