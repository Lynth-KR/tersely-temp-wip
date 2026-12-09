// SPDX-License-Identifier: MIT

use super::super::definition::{Definition, Examples, Kind, Reads};
use crate::diagnostic::Severity;

pub(super) const AMBIGUITY: Definition = Definition {
    name: "Ambiguity",
    reports_as: None,
    description: "An ambiguous shorthand, such as and/or, etc. or e.g.",
    notes: &[
        "Avoid ambiguous shorthand, open-ended lists, and Latin abbreviations.",
        "Unlike vale-llm-slop, this rule does not flag slash-separated file paths.",
        "`\\s` reads Unicode, so the no-break space around the slash of `and/or` matches.",
    ],
    message: "'%s' is ambiguous. Write out what it stands for, as the code shows it: the alternatives, the items or the condition. Ask for them if the code does not show them.",
    kind: Kind::Existence,
    level: Severity::Error,
    reads: Reads::Default,
    ascii: false,
    ignore_case: true,
    tokens: &[
        r"\band\s*/\s*or\b",
        r"(?<!/)\betc\.?(?!/)",
        r"\be\.g\.",
        r"\bi\.e\.",
        r"\band\s+so\s+(?:on|forth)\b",
        r"\bas\s+(?:required|necessary|applicable)\b",
        r"\bif\s+(?:required|necessary|applicable)\b",
    ],
    exceptions: &[],
    classes: &[],
    examples: Examples {
        positive: &[
            "Pass a font and/or a recipe.",
            "Check the headers, tables, etc.",
            "Pass a font and / or a recipe.",
        ],
        negative: &[
            "Edit src/engine/main.rs first.",
            "Read docs/dev/writing.md before committing.",
            "Read /etc/hosts before connecting.",
        ],
    },
};
