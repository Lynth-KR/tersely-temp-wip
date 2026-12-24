// SPDX-License-Identifier: MIT
//! This module implements the `ambiguous-sentence-boundary` rule, which reports a line that ends without a stop
//! although the next word fits on it.

use std::collections::HashSet;

use crate::outcome::diagnostic::{Explanation, Finding, RuleDoc, RuleScope, Severity};
use crate::parse::Unit;
use crate::rules::report::sentence_units;
use crate::rules::{CheckContext, Rule};
use crate::text::position::{CharCount, LineNumber};
use crate::text::words::first_unbreakable_text;

/// This rule reports a line without a stop at its end whose width does not explain the line break.
/// Either the author omitted the stop of the sentence, or the sentence continues and the break has no reason.
/// Only the author knows which of the two is true, so no fix changes the line.
pub(crate) struct AmbiguousSentenceBoundary;

/// Returns the shortest text at the start of the line `number` of `unit` that a join adds to the line before it.
/// `lines` contains the text of the author, because a mask replaces an ignored token in the text of `unit`.
fn joinable_text<'a>(unit: &Unit, number: LineNumber, lines: &'a [String]) -> &'a str {
    let Some(content) = unit.content_of_line(number) else {
        return "";
    };
    let line_tail = lines[number.index()].get(content.start.get()..).unwrap_or_default();
    let content_text = line_tail.get(..content.text.len()).unwrap_or(line_tail);
    let unbreakable_text = first_unbreakable_text(content_text);
    // If an author cannot break the content, a join also moves the text after it, such as a closing `*/`.
    // So that text counts toward the length of the joined line.
    if content_text.trim() == unbreakable_text { line_tail.trim() } else { unbreakable_text }
}

impl Rule for AmbiguousSentenceBoundary {
    fn id(&self) -> &'static str {
        "ambiguous-sentence-boundary"
    }

    fn description(&self) -> &'static str {
        "A line that ends without a stop although the next word fits on it."
    }

    fn default_severity(&self) -> Severity {
        Severity::Warning
    }

    fn scope(&self) -> RuleScope {
        RuleScope::Prose
    }

    fn doc(&self) -> RuleDoc {
        RuleDoc {
            file_name: "a.py",
            bad_example: "# Build the cache\n# Load the rows from the file.\n".to_string(),
            good_example: "# Build the cache.\n# Load the rows from the file.\n".to_string(),
            explanation: Explanation {
                coverage: &[
                    "The rule reports a line that ends without a stop although the next word fits on it.",
                    "Here, a stop is `.`, `?` or `!`, because a sentence can continue after a colon.",
                    "The setting `line-length` determines the width of a line in a comment, and `document-line-length` determines it in a document.",
                    "Without `document-line-length`, the rule reports each line of a document without a stop, except the last line of a paragraph.",
                    "",
                    "These line ends are no findings:",
                    "",
                    "- The end of a line that contains only a tag that `paragraph-tags` names, such as `SAFETY:`",
                    "- A line of a paragraph without a stop at its end, because `sentence` reports that paragraph",
                    "- A hard line break of Markdown: two spaces, a backslash or `<br>` at the end of a line",
                    "- The end of a line in a line block of reStructuredText",
                    "- `\\n` of Doxygen",
                ],
                reason: &[
                    "Either the author omitted the stop of the sentence, or the sentence continues and its line break has no reason.",
                    "Only the author knows which of the two is true, so the rule has no fix.",
                ],
                resolution: &[
                    "- If the sentence ends on this line, end it with a stop.",
                    "- If the sentence continues, join the next line to it.",
                    "",
                    "If the project breaks the lines of its documents at a width, set `document-line-length` to that width.",
                    "If it breaks them by hand, lower the rule to `suggestion` for them in `per-file-severity`.",
                ],
            },
        }
    }

    fn check(&self, ctx: &CheckContext<'_>, findings: &mut Vec<Finding>) {
        let width = if ctx.is_document() {
            ctx.options.document_line_length.map_or(CharCount::MAX, CharCount::new)
        } else {
            CharCount::new(ctx.options.line_length)
        };
        let message = "the sentence boundary is ambiguous: end the sentence with a stop if it ends here, or join the next line if the sentence continues, because its next word fits on this line";
        for (_, unit) in sentence_units(ctx.prose) {
            let Some(last_number) = unit.last_line() else {
                continue;
            };
            // `sentence` reports a unit without a stop at its end.
            // The lines of such a unit are not necessarily sentences, as in a list of commands.
            if !unit.ends_with_sentence_stop(last_number) {
                continue;
            }
            let spans = unit.sentence_spans();
            let mut boundaries: HashSet<LineNumber> = spans
                .windows(2)
                .filter_map(|pair| {
                    let end_number = pair[0].end.line;
                    let start_number = pair[1].start.line;
                    if start_number > end_number { Some(end_number) } else { None }
                })
                .collect();
            boundaries.extend(unit.lines_ending_with_line_stop());
            for pair in unit.lines().windows(2) {
                let number = pair[0].line_number;
                let next_number = pair[1].line_number;
                if boundaries.contains(&number) || ctx.has_hard_break(number) {
                    continue;
                }
                let line_chars = CharCount::of(ctx.measured_lines[number.index()].trim_end());
                let next_chars = CharCount::of(joinable_text(unit, next_number, ctx.measured_lines));
                if line_chars + CharCount::new(1) + next_chars <= width {
                    findings.push(self.finding(number, ctx.column(number, pair[0].start), message));
                }
            }
        }
    }
}
