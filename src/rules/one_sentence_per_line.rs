// SPDX-License-Identifier: MIT
//! Implements the `OneSentencePerLine` layout rule that enforces a single sentence per line.

use std::collections::HashSet;

use crate::diagnostic::{Finding, FixKind, ProseNeed, RuleDoc, RuleScope};
use crate::rules::{CheckContext, Rule, make_finding};

/// Reports lines that contain more than one sentence.
pub(crate) struct OneSentencePerLine;

impl Rule for OneSentencePerLine {
    fn id(&self) -> &'static str {
        "OneSentencePerLine"
    }

    fn description(&self) -> &'static str {
        "Two sentences on one line."
    }

    fn scope(&self) -> RuleScope {
        RuleScope::Prose
    }

    fn prose_need(&self) -> ProseNeed {
        ProseNeed::Always
    }

    fn fix_kind(&self) -> FixKind {
        FixKind::Layout
    }

    fn doc(&self) -> RuleDoc {
        RuleDoc {
            name: "a.py",
            bad: "# Read the file. Then parse it.\n".to_string(),
            good: "# Read the file.\n# Then parse it.\n".to_string(),
            remedy: "Start each sentence on a line of its own. `tersely check --fix` does it.",
        }
    }

    fn check(&self, ctx: &CheckContext<'_>, out: &mut Vec<Finding>) {
        let message = "two sentences on one line: start the second on a line of its own";
        for unit in &ctx.view.units {
            if !unit.holds_sentences() || unit.line_numbers().is_empty() {
                continue;
            }
            let spans: Vec<((usize, usize), (usize, usize))> =
                unit.sentences.iter().map(|&(start, end)| (unit.place(start), unit.end_place(end))).collect();
            let mut reported = HashSet::new();
            for win in spans.windows(2) {
                let (_, end) = win[0];
                let (start, _) = win[1];
                if end.0 == start.0 && reported.insert(start.0) {
                    out.push(make_finding(start.0, self.id(), message, None, start.1));
                }
            }
        }
    }
}
