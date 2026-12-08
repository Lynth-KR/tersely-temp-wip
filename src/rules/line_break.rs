// SPDX-License-Identifier: MIT
//! Implements the `LineBreak` layout rule joining wrapped prose lines when width allows.

use std::collections::HashSet;
use std::sync::OnceLock;

use regex::Regex;

use crate::diagnostic::{Finding, FixKind, ProseNeed, RuleDoc, RuleScope};
use crate::document::Unit;
use crate::rules::helpers::ends_with_stop;
use crate::rules::{CheckContext, Rule, make_finding};
use crate::text::unit_re;

/// Reports sentences that wrap early onto the next line even though the next word fits.
pub(crate) struct LineBreak;

fn line_stop_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r#"[.!?]["')\]`*_]*\z"#))
}

fn ends_line_with_stop(unit: &Unit, line: usize) -> bool {
    let text: String = unit
        .text
        .chars()
        .zip(unit.places.iter())
        .filter_map(|(ch, place)| match place {
            Some((l, _)) if *l == line => Some(ch),
            _ => None,
        })
        .collect();
    line_stop_re().is_match(text.trim_end())
}

fn next_word(unit: &Unit, line: usize) -> &str {
    let raw = unit.raw.get(&line).map_or("", |(s, _)| s.as_str());
    unit_re().find(raw).map_or("", |m| m.as_str())
}

fn joined_text(unit: &Unit, line: usize, lines: &[String]) -> String {
    let word = next_word(unit, line);
    if word.is_empty() {
        return String::new();
    }
    let (raw, column) = unit.raw.get(&line).map_or(("", 0), |(s, c)| (s.as_str(), *c));
    if raw.trim() != word {
        return word.to_string();
    }
    let source = &lines[line - 1];
    let col_byte = source.char_indices().nth(column).map_or(source.len(), |(b, _)| b);
    let Some(rel) = source[col_byte..].find(word) else {
        return word.to_string();
    };
    source[col_byte + rel..].trim_end().to_string()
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
        let width = if ctx.is_markdown {
            ctx.options.markdown_line_length.unwrap_or(usize::MAX)
        } else {
            ctx.options.line_length
        };
        let message = "a sentence breaks before its line is full: join the next line to it";
        for unit in &ctx.view.units {
            let numbers = unit.line_numbers();
            if !unit.holds_sentences() || numbers.is_empty() || !ends_with_stop(unit) {
                continue;
            }
            if let Some(tag_line) = unit.tag_line {
                let tag_end = ctx.lines[tag_line - 1].trim_end().chars().count();
                let word_len = next_word(unit, numbers[0]).chars().count();
                if tag_end.saturating_add(1).saturating_add(word_len) <= width
                    && !(ctx.is_markdown && ctx.hard_breaks.contains(&tag_line))
                {
                    out.push(make_finding(tag_line, self.id(), message, None, tag_end + 1));
                }
            }
            let spans: Vec<((usize, usize), (usize, usize))> =
                unit.sentences.iter().map(|&(start, end)| (unit.place(start), unit.end_place(end))).collect();
            let mut boundaries: HashSet<usize> = spans
                .windows(2)
                .filter_map(|win| {
                    let end_line = win[0].1.0;
                    let start_line = win[1].0.0;
                    if start_line > end_line { Some(end_line) } else { None }
                })
                .collect();
            for &number in &numbers {
                if ends_line_with_stop(unit, number) {
                    boundaries.insert(number);
                }
            }
            for win in numbers.windows(2) {
                let number = win[0];
                let following = win[1];
                if boundaries.contains(&number) {
                    continue;
                }
                if ctx.is_markdown && ctx.hard_breaks.contains(&number) {
                    continue;
                }
                let cur_len = ctx.lines[number - 1].trim_end().chars().count();
                let join_len = joined_text(unit, following, ctx.lines).chars().count();
                if cur_len.saturating_add(1).saturating_add(join_len) <= width {
                    out.push(make_finding(number, self.id(), message, None, unit.first_column(number)));
                }
            }
        }
    }
}
