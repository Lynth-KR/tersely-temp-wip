// SPDX-License-Identifier: MIT
//! Implements the `OneSentencePerLine` layout rule that enforces a single sentence per line.

use std::collections::HashSet;

use crate::diagnostic::{Finding, FixKind, ProseNeed, RuleDoc, RuleScope};
use crate::rules::helpers::sentence_units;
use crate::rules::{CheckContext, Rule};

/// Reports lines that contain more than one sentence.
pub(crate) struct OneSentencePerLine;

/// The identifier of the rule.
pub(crate) const ONE_SENTENCE_PER_LINE: &str = "OneSentencePerLine";

impl Rule for OneSentencePerLine {
    fn id(&self) -> &'static str {
        ONE_SENTENCE_PER_LINE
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
        for (_, unit) in sentence_units(ctx.view) {
            let spans = unit.sentence_spans();
            let mut reported = HashSet::new();
            for win in spans.windows(2) {
                let (end, start) = (win[0].end, win[1].start);
                if end.line == start.line && reported.insert(start.line) {
                    out.push(self.finding(start.line(), ctx.column(start.line(), start.offset()), message));
                }
            }
        }
    }
}
