// SPDX-License-Identifier: MIT
//! Implements the `Sentence` rule checking sentence stops and uniform list item endings.

use std::collections::{HashMap, HashSet};

use crate::diagnostic::{Finding, ProseNeed, RuleDoc, RuleScope};
use crate::rules::helpers::ends_with_stop;
use crate::rules::{CheckContext, Rule, make_finding};

/// Reports prose units missing terminal punctuation and inconsistently punctuated lists.
pub(crate) struct Sentence;

impl Rule for Sentence {
    fn id(&self) -> &'static str {
        "Sentence"
    }

    fn description(&self) -> &'static str {
        "Comment text without a stop at its end, or a list whose items end in two ways."
    }

    fn scope(&self) -> RuleScope {
        RuleScope::Prose
    }

    fn prose_need(&self) -> ProseNeed {
        ProseNeed::Always
    }

    fn doc(&self) -> RuleDoc {
        RuleDoc {
            name: "a.py",
            bad: "x = 1  # the count\n".to_string(),
            good: "x = 1  # The count of rows starts at one.\n".to_string(),
            remedy: "Write a full sentence, and end it with a period.",
        }
    }

    fn check(&self, ctx: &CheckContext<'_>, out: &mut Vec<Finding>) {
        let prose_indices: Vec<usize> = ctx
            .view
            .units
            .iter()
            .enumerate()
            .filter(|(_, u)| u.holds_sentences() && !u.line_numbers().is_empty())
            .map(|(idx, _)| idx)
            .collect();
        let stops: HashMap<usize, bool> =
            prose_indices.iter().map(|&idx| (idx, ends_with_stop(&ctx.view.units[idx]))).collect();
        let mut continued: HashSet<usize> = HashSet::new();

        for (lead, listed) in &ctx.view.lists {
            let Some(lead_idx) = *lead else {
                continue;
            };
            let lead_unit = &ctx.view.units[lead_idx];
            if !lead_unit.text.trim_end().ends_with(':') {
                continue;
            }
            let items: Vec<usize> = listed.iter().copied().filter(|idx| stops.contains_key(idx)).collect();
            if items.is_empty() {
                continue;
            }
            continued.extend(&items);
            let first_stop = stops[&items[0]];
            for &idx in &items {
                if stops[&idx] != first_stop
                    && let Some(&last) = ctx.view.units[idx].line_numbers().last()
                {
                    let unit = &ctx.view.units[idx];
                    out.push(make_finding(
                        last,
                        self.id(),
                        "the items of this list end in two ways: end every item with a period, or none",
                        None,
                        unit.first_column(last),
                    ));
                }
            }
        }

        let suffix = if ctx.is_markdown {
            ""
        } else {
            ", mark code as code (a fence, or `::` in a docstring), or delete a comment that only repeats the code"
        };
        let message = format!(
            "the text does not end with a stop (\".\", \"?\", \"!\" or \":\"): write a full sentence with a verb and a stop{suffix}"
        );
        for &idx in &prose_indices {
            if !stops[&idx]
                && !continued.contains(&idx)
                && let Some(&last) = ctx.view.units[idx].line_numbers().last()
            {
                let unit = &ctx.view.units[idx];
                out.push(make_finding(last, self.id(), message.clone(), None, unit.first_column(last)));
            }
        }
    }
}
