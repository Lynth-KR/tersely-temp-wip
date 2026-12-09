// SPDX-License-Identifier: MIT

use super::super::phrases::{Boundary, Entry, PhraseSpec, Phrases};
use super::super::rule::{Examples, Meta, Reads, Rule};
use crate::diagnostic::Severity;

pub(super) static AMBIGUITY: Rule = Rule {
    meta: Meta {
        name: "Ambiguity",
        reports_as: None,
        description: "An ambiguous shorthand, such as and/or, etc. or e.g.",
        notes: &[
            "Avoid ambiguous shorthand, open-ended lists, and Latin abbreviations.",
            "Unlike vale-llm-slop, this rule does not flag slash-separated file paths.",
            "The no-break space around the slash of `and/or` reads as white space.",
            "`if applicable` is a finding of `EmptyQualifiers`, so this rule skips it.",
        ],
        message: "'%s' is ambiguous. Write out what it stands for, as the code shows it: the alternatives, the items or the condition. Ask for them if the code does not show them.",
        level: Severity::Error,
        reads: Reads::Default,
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
