// SPDX-License-Identifier: MIT
//! This module implements the `LineBreak` layout rule, which joins wrapped prose lines when the width allows.

use std::collections::HashSet;

use crate::diagnostic::{Finding, FixKind, ProseNeed, RuleDoc, RuleScope};
use crate::extract::document::{Tag, Unit};
use crate::extract::text::UNIT_RE;
use crate::rules::helpers::sentence_units;
use crate::rules::{CheckContext, Rule};

/// This rule reports sentences that wrap early onto the next line even though the next word fits.
pub(crate) struct LineBreak;

fn next_word(unit: &Unit, line: usize) -> &str {
    let raw = unit.raw.get(&line).map_or("", |raw| raw.text.as_str());
    UNIT_RE.find(raw).map_or("", |m| m.as_str())
}

fn joined_text(unit: &Unit, line: usize, lines: &[String]) -> String {
    let word = next_word(unit, line);
    if word.is_empty() {
        return String::new();
    }
    let (raw, column) = unit.raw.get(&line).map_or(("", 0), |raw| (raw.text.as_str(), raw.first_offset));
    // The text after the word on its line, such as a closing `*/`, counts too, so no join puts the line past the width.
    if raw.trim() != word {
        return word.to_string();
    }
    let source = &lines[line - 1];
    let Some(rel) = source.get(column..).and_then(|rest| rest.find(word)) else {
        return word.to_string();
    };
    source[column + rel..].trim_end().to_string()
}

impl Rule for LineBreak {
    fn id(&self) -> &'static str {
        "LineBreak"
    }

    fn description(&self) -> &'static str {
        "A line that breaks inside a sentence before the line is full."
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
            bad: "# The cache holds\n# one entry.\n".to_string(),
            good: "# The cache holds one entry.\n".to_string(),
            remedy: "Break a sentence only where the line is full. `tersely check --fix` does it.",
        }
    }

    fn check(&self, ctx: &CheckContext<'_>, out: &mut Vec<Finding>) {
        let width = if ctx.is_markdown() {
            ctx.options.markdown_line_length.unwrap_or(usize::MAX)
        } else {
            ctx.options.line_length
        };
        let message = "a sentence breaks before its line is full: join the next line to it";
        for (_, unit) in sentence_units(ctx.view) {
            if !unit.ends_with_stop(unit.last_line()) {
                continue;
            }
            if let Tag::Header(tag_line) = unit.tag {
                let tag_end = ctx.lines[tag_line - 1].trim_end().chars().count();
                let word_len = next_word(unit, unit.first_line()).chars().count();
                if tag_end.saturating_add(1).saturating_add(word_len) <= width && !ctx.has_hard_break(tag_line) {
                    out.push(self.finding(tag_line, tag_end + 1, message));
                }
            }
            let spans = unit.sentence_spans();
            let mut boundaries: HashSet<usize> = spans
                .windows(2)
                .filter_map(|win| {
                    let end_line = win[0].end.line();
                    let start_line = win[1].start.line();
                    if start_line > end_line { Some(end_line) } else { None }
                })
                .collect();
            boundaries.extend(unit.lines_ending_with_stop());
            for win in unit.lines().windows(2) {
                let number = win[0].line;
                let following = win[1].line;
                if boundaries.contains(&number) {
                    continue;
                }
                if ctx.has_hard_break(number) {
                    continue;
                }
                let cur_len = ctx.lines[number - 1].trim_end().chars().count();
                let join_len = joined_text(unit, following, ctx.lines).chars().count();
                if cur_len.saturating_add(1).saturating_add(join_len) <= width {
                    out.push(self.finding(number, ctx.column(number, win[0].first), message));
                }
            }
        }
    }
}
