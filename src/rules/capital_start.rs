// SPDX-License-Identifier: MIT
//! This module implements the `capital-start` rule.
//! The rule requires each sentence of prose to start with a capital letter.

use crate::outcome::diagnostic::{Explanation, Finding, RuleDoc, RuleScope};
use crate::parse::CodeMark;
use crate::rules::report::sentence_units;
use crate::rules::{CheckContext, Rule};
use crate::text::position::CharCount;

/// This rule reports a sentence that starts with a small letter.
pub(crate) struct CapitalStart;

impl Rule for CapitalStart {
    fn id(&self) -> &'static str {
        "capital-start"
    }

    fn description(&self) -> &'static str {
        "A sentence that starts with a small letter."
    }

    fn scope(&self) -> RuleScope {
        RuleScope::Prose
    }

    fn doc(&self) -> RuleDoc {
        RuleDoc {
            file_name: "a.py",
            bad_example: "# the count of rows starts at one.\nx = 1\n".to_string(),
            good_example: "# The count of rows starts at one.\nx = 1\n".to_string(),
            explanation: Explanation {
                coverage: &[
                    "The rule reports a sentence of prose that starts with a small letter.",
                    "It also reads the text of a tag, such as the description of a parameter.",
                    "",
                    "These texts are no findings:",
                    "",
                    "- A sentence that starts with code, a digit or a mark",
                    "- An item of a list after a sentence that ends with a colon, because the list continues that sentence",
                    "- The reason of a directive of Tersely",
                ],
                reason: &[
                    "Tersely requires one form for every comment, so each sentence starts with a capital letter and ends with a stop.",
                ],
                resolution: &[
                    "- Start the sentence with a capital letter.",
                    "- Mark a name of code as code.",
                    "- Add a name that starts in small letters, such as `npm`, to the setting `lowercase-words`.",
                ],
            },
        }
    }

    fn check(&self, ctx: &CheckContext<'_>, findings: &mut Vec<Finding>) {
        let units = &ctx.prose.units;
        // A list after a sentence that ends with a colon continues that sentence.
        // So the items of that list can start in lowercase or uppercase.
        let mut is_continued_item = vec![false; units.len()];
        for list in &ctx.prose.lists {
            if list.lead_unit_index.is_some_and(|lead| units[lead].text.trim_end().ends_with(':')) {
                for &index in &list.item_unit_indices {
                    is_continued_item[index] = true;
                }
            }
        }
        for (unit_index, unit) in sentence_units(ctx.prose) {
            // The reason of a directive of Tersely continues the directive after its colon.
            if is_continued_item[unit_index] || unit.is_directive_reason {
                continue;
            }
            for span in &unit.sentences {
                let sentence = &unit.text[span.byte_range()];
                let Some(first_char) = sentence.chars().next() else {
                    continue;
                };
                if !first_char.is_lowercase() {
                    continue;
                }
                let word = sentence.split(|ch: char| !(ch.is_alphanumeric() || ch == '-' || ch == '_')).next();
                if word.is_some_and(|word| ctx.options.lowercase_words.iter().any(|allowed| allowed == word)) {
                    continue;
                }
                let Some(place) = unit.place(span.start) else {
                    continue;
                };
                let code_remedy = unit
                    .code_mark_at(span.start)
                    .and_then(CodeMark::text_notation)
                    .map_or(String::new(), |notation| format!("mark a name of code with {notation}, "));
                let mut finding = self.finding_at(
                    ctx,
                    place,
                    format!(
                        "a sentence that starts with \"{first_char}\": start it with a capital letter, {code_remedy}or \
                         add a name that starts in small letters to `lowercase-words`"
                    ),
                );
                finding.length = CharCount::new(1);
                findings.push(finding);
            }
        }
    }
}
