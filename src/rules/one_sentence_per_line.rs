// SPDX-License-Identifier: MIT
//! This module implements the `one-sentence-per-line` layout rule, which enforces a single sentence per line.

use std::collections::HashSet;

use crate::outcome::diagnostic::{Explanation, Finding, RuleDoc, RuleScope};
use crate::rules::report::sentence_units;
use crate::rules::{CheckContext, Rule};

/// This rule reports lines that contain more than one sentence.
pub(crate) struct OneSentencePerLine;

pub(crate) const ONE_SENTENCE_PER_LINE: &str = "one-sentence-per-line";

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

    fn doc(&self) -> RuleDoc {
        RuleDoc {
            file_name: "a.py",
            bad_example: "# Read the file. Then parse it.\n".to_string(),
            good_example: "# Read the file.\n# Then parse it.\n".to_string(),
            explanation: Explanation {
                coverage: &[
                    "The rule reports a sentence that starts on the line where another sentence ends.",
                    "A stop without a blank after it, such as the one in `os.Exit`, does not end a sentence.",
                    "Neither does the stop of `et al.`, `cf.` or `vs.`.",
                ],
                reason: &["With one sentence on each line, a diff shows each changed sentence and no other."],
                resolution: &["Start each sentence on a line of its own."],
            },
        }
    }

    fn check(&self, ctx: &CheckContext<'_>, findings: &mut Vec<Finding>) {
        let message = "two sentences on one line: start the second on a line of its own";
        for (_, unit) in sentence_units(ctx.prose) {
            let spans = unit.sentence_spans();
            let mut reported_lines = HashSet::new();
            for pair in spans.windows(2) {
                let (end, start) = (pair[0].end, pair[1].start);
                if end.line == start.line && reported_lines.insert(start.line) {
                    findings.push(self.finding_at(ctx, start, message));
                }
            }
        }
    }
}
