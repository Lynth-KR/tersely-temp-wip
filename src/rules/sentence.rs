// SPDX-License-Identifier: MIT
//! This module implements the `Sentence` rule, which checks sentence stops and uniform list item endings.

use crate::diagnostic::{Finding, ProseNeed, RuleDoc, RuleScope};
use crate::rules::helpers::sentence_units;
use crate::rules::{CheckContext, Rule};

/// This struct records whether a prose unit ends with a stop, and the last line of its text.
#[derive(Clone, Copy)]
struct Prose {
    stop: bool,
    last: usize,
}

/// This rule reports prose units missing terminal punctuation and inconsistently punctuated lists.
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
        let units = &ctx.view.units;
        let mut prose: Vec<Option<Prose>> = vec![None; units.len()];
        for (idx, unit) in sentence_units(ctx.view) {
            let last = unit.last_line();
            prose[idx] = Some(Prose { stop: unit.ends_with_stop(last), last });
        }
        let mut continued = vec![false; units.len()];

        for list in &ctx.view.lists {
            let Some(lead_idx) = list.lead else {
                continue;
            };
            if !units[lead_idx].text.trim_end().ends_with(':') {
                continue;
            }
            let items: Vec<(usize, Prose)> = list
                .items
                .iter()
                .filter_map(|&idx| prose.get(idx).copied().flatten().map(|item| (idx, item)))
                .collect();
            let Some(&(_, first)) = items.first() else {
                continue;
            };
            for &(idx, item) in &items {
                continued[idx] = true;
                if item.stop != first.stop {
                    out.push(self.finding(
                        item.last,
                        ctx.column(item.last, units[idx].first_offset(item.last)),
                        "the items of this list end in two ways: end every item with a period, or none",
                    ));
                }
            }
        }

        let suffix = if ctx.is_markdown() {
            ""
        } else {
            ", mark code as code (a fence, or `::` in a docstring), or delete a comment that only repeats the code"
        };
        let message = format!(
            "the text does not end with a stop (\".\", \"?\", \"!\" or \":\"): write a full sentence with a verb and a stop{suffix}"
        );
        for (idx, item) in prose.iter().enumerate() {
            if let Some(item) = item
                && !item.stop
                && !continued[idx]
            {
                out.push(self.finding(
                    item.last,
                    ctx.column(item.last, units[idx].first_offset(item.last)),
                    message.clone(),
                ));
            }
        }
    }
}
