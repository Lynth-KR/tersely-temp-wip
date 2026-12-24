// SPDX-License-Identifier: MIT
//! This module implements the `sentence` rule, which checks sentence stops and uniform list item endings.

use crate::outcome::diagnostic::{Explanation, Finding, RuleDoc, RuleScope};
use crate::rules::report::sentence_units;
use crate::rules::{CheckContext, Rule};
use crate::text::position::LineNumber;

#[derive(Clone, Copy)]
struct UnitEnding {
    has_stop: bool,
    last_line: LineNumber,
}

/// This rule reports prose units missing terminal punctuation and inconsistently punctuated lists.
pub(crate) struct Sentence;

impl Rule for Sentence {
    fn id(&self) -> &'static str {
        "sentence"
    }

    fn description(&self) -> &'static str {
        "Comment text without a stop at its end, or a list whose items end in two ways."
    }

    fn scope(&self) -> RuleScope {
        RuleScope::Prose
    }

    fn doc(&self) -> RuleDoc {
        RuleDoc {
            file_name: "a.py",
            bad_example: "x = 1  # the count\n".to_string(),
            good_example: "x = 1  # The count of rows starts at one.\n".to_string(),
            explanation: Explanation {
                coverage: &[
                    "The rule reports a paragraph or a list item without a stop (`.`, `?`, `!` or `:`) at its end.",
                    "It also reads a comment after code.",
                    "An annotation such as `TODO:`, `TODO(name):` or `FIXME:` starts a paragraph, and the text after it needs a stop.",
                    "",
                    "A list after a sentence that ends with a colon continues that sentence, even across a blank line.",
                    "Its items need no stop, but they must all end in the same way.",
                    "The rule compares only whether an item ends with a stop.",
                    "So `- a,` and `- b.` end in two ways, and `- a,` and `- b` do not.",
                    "",
                    "A heading, a table and a text that ends with a URL need no stop.",
                ],
                reason: &[
                    "A full sentence states a claim that a reader can check against the code, and a phrase states none.",
                    "So Tersely requires one form for every comment, also for a short comment at the end of a line of code.",
                    "",
                    "Other linters and style guides allow a phrase there, such as `# Compensate for border` in PEP 8.",
                    "If a project does not want one form in every comment, Tersely does not suit the project.",
                ],
                resolution: &[
                    "- Write a full sentence with a verb, and end it with a stop.",
                    "- Delete a comment that only repeats the code.",
                    "- Mark code as code, such as with a fence.",
                    "- End every item of a list with a period, or none.",
                ],
            },
        }
    }

    fn check(&self, ctx: &CheckContext<'_>, findings: &mut Vec<Finding>) {
        let units = &ctx.prose.units;
        let mut endings: Vec<Option<UnitEnding>> = vec![None; units.len()];
        for (unit_index, unit) in sentence_units(ctx.prose) {
            let Some(last_line) = unit.last_line() else {
                continue;
            };
            endings[unit_index] = Some(UnitEnding { has_stop: unit.ends_with_sentence_stop(last_line), last_line });
        }
        let mut is_continued_item = vec![false; units.len()];

        for list in &ctx.prose.lists {
            let Some(lead_index) = list.lead_unit_index else {
                continue;
            };
            if !units[lead_index].text.trim_end().ends_with(':') {
                continue;
            }
            let items: Vec<(usize, UnitEnding)> = list
                .item_unit_indices
                .iter()
                .filter_map(|&unit_index| endings.get(unit_index).copied().flatten().map(|ending| (unit_index, ending)))
                .collect();
            let Some(&(_, first_ending)) = items.first() else {
                continue;
            };
            for &(unit_index, ending) in &items {
                is_continued_item[unit_index] = true;
                if ending.has_stop != first_ending.has_stop {
                    findings.push(self.finding(
                        ending.last_line,
                        ctx.column(ending.last_line, units[unit_index].first_byte_on_line(ending.last_line)),
                        "the items of this list end in two ways: end every item with a period, or none",
                    ));
                }
            }
        }

        let suffix = if ctx.is_document() {
            ""
        } else {
            ", mark code as code (a fence, or `::` in a docstring), or delete a comment that only repeats the code"
        };
        let message = format!(
            "the text does not end with a stop (\".\", \"?\", \"!\" or \":\"): write a full sentence with a verb and a stop{suffix}"
        );
        for (unit_index, ending) in endings.iter().enumerate() {
            if let Some(ending) = ending
                && !ending.has_stop
                && !is_continued_item[unit_index]
            {
                findings.push(self.finding(
                    ending.last_line,
                    ctx.column(ending.last_line, units[unit_index].first_byte_on_line(ending.last_line)),
                    message.clone(),
                ));
            }
        }
    }
}
