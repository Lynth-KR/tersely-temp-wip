// SPDX-License-Identifier: MIT
//! This module implements the `table` rule, which reports the tables of documents and doc comments.

use crate::outcome::diagnostic::{Explanation, Finding, RuleDoc, RuleScope};
use crate::parse::Skip;
use crate::rules::report::report_skip_runs;
use crate::rules::{CheckContext, Rule};

/// This rule reports each table that a reader of a document or of a doc comment found.
/// No documentation says what a cell contains, so a table provides no prose and no rule of prose reads it.
pub(crate) struct Table;

impl Rule for Table {
    fn id(&self) -> &'static str {
        "table"
    }

    fn description(&self) -> &'static str {
        "A table in a document or a doc comment, which no rule of prose reads."
    }

    fn scope(&self) -> RuleScope {
        RuleScope::Prose
    }

    fn doc(&self) -> RuleDoc {
        RuleDoc {
            file_name: "a.md",
            bad_example: "| Name | Use |\n|---|---|\n| `run` | Runs the job. |\n".to_string(),
            good_example: "- `run` runs the job.\n".to_string(),
            explanation: Explanation {
                coverage: &[
                    "The rule reports a table in a document, or in a doc comment whose format `[doc-formats]` names:",
                    "",
                    "- A table of Markdown or of HTML",
                    "- A grid table, a simple table and the directives `table`, `list-table` and `csv-table` of reStructuredText",
                    "- A `<list type=\"table\">` of C#",
                    "- A table of Zig",
                    "",
                    "The rule `aligned` reports a table in any other comment.",
                ],
                reason: &[
                    "No documentation says whether a cell contains a sentence or a value.",
                    "So no rule of prose reads a table, and prose in it escapes every rule of prose.",
                ],
                resolution: &[
                    "- Write the cells as sentences or as a list.",
                    "- Put a table of data between `tersely-off[table]: <why it must be a table>` and `tersely-on`.",
                ],
            },
        }
    }

    fn check(&self, ctx: &CheckContext<'_>, findings: &mut Vec<Finding>) {
        let message = "a table, which no rule of prose reads: write its cells as sentences or as a list, or place the table between `tersely-off[table]: <why it must be a table>` and `tersely-on`";
        report_skip_runs(self, ctx, findings, Skip::Table, message);
    }
}
