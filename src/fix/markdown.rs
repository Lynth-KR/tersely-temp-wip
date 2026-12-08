// SPDX-License-Identifier: MIT
//! This module computes reflow and sentence-splitting edits for Markdown files.

use std::collections::HashSet;

use crate::config::Config;
use crate::diagnostic::Finding;
use crate::document::Unit;
use crate::engine::Reuse;
use crate::error::Result;
use crate::markdown::{HARD_BREAK_RE, directive_comments, inline_directive_lines, lead_free, segment_of_file};
use crate::rules::ONE_SENTENCE_PER_LINE;
use crate::suppress::suppressions;
use crate::text::{CONTINUATION_LEAD_RE, LINE_LEAD_RE};

use crate::vale::ValePool;

use super::reflow::{BLOCK_START_RE, Block, Reflow, Shape, reflow_unit, single_owner_runs};
use super::{Edit, ReflowContext};

fn width_of(config: &Config) -> usize {
    config.markdown_line_length.unwrap_or(usize::MAX)
}

fn md_reflow_runs(lines: &[&str], units: &[Unit], width: usize, joined_only: impl Fn(usize) -> bool) -> Vec<Reflow> {
    let mut found = Vec::new();
    let hard_re = &*HARD_BREAK_RE;
    let lead_re = &*LINE_LEAD_RE;
    let cont_re = &*CONTINUATION_LEAD_RE;
    let block_re = &*BLOCK_START_RE;

    for (unit, numbers) in single_owner_runs(units) {
        if unit.tag.is_tagged() {
            continue;
        }
        let last_number = numbers[numbers.len() - 1];
        if last_number > lines.len() {
            continue;
        }
        let raw: Vec<&str> = numbers.iter().map(|&n| lines[n - 1]).collect();
        if raw[..raw.len() - 1].iter().any(|line| hard_re.is_match(line)) {
            continue;
        }
        let head = lead_re.find(raw[0]).map_or("", |m| m.as_str()).to_string();
        let rest: String = head.chars().map(|c| if c == '>' || c.is_whitespace() { c } else { ' ' }).collect();
        let rest_len = rest.len();
        let marks = rest.chars().filter(|&c| c == '>').count();

        let mut shaped = true;
        for line in &raw[1..] {
            let Some(m) = cont_re.find(line) else {
                shaped = false;
                break;
            };
            if m.end() < rest_len {
                shaped = false;
                break;
            }
            let prefix_end = line.floor_char_boundary(rest_len);
            if line[..prefix_end].chars().filter(|&c| c == '>').count() != marks {
                shaped = false;
                break;
            }
        }
        if !shaped {
            continue;
        }
        let mut body = Vec::with_capacity(raw.len());
        body.push(&raw[0][head.len()..]);
        for line in &raw[1..] {
            let prefix_end = line.floor_char_boundary(rest_len);
            body.push(&line[prefix_end..]);
        }
        let split = !numbers.iter().any(|&n| joined_only(n));
        let shape = Shape { head, rest, body, suffix: String::new() };
        if let Some(new) = reflow_unit(&Block { unit, numbers: &numbers, raw: &raw }, shape, width, split) {
            let opens_block = new[1..].iter().any(|line| {
                let start_byte = line.floor_char_boundary(rest_len);
                block_re.is_match(&line[start_byte..])
            });
            if !opens_block {
                found.push(Reflow { first: numbers[0], last: last_number, lines: new });
            }
        }
    }
    found
}

/// A `Split` is a place in a line where a sentence starts, and the fix moves that sentence to a line of its own.
struct Split {
    line: usize,
    /// `space` is the byte where the blank before the sentence starts.
    space: usize,
    /// `start` is the byte where the sentence starts.
    start: usize,
    /// `marks` holds the quote marks and the blanks that lead the new line.
    marks: String,
}

fn sentence_splits(lines: &[&str], units: &[Unit], rows: &HashSet<usize>) -> Vec<Split> {
    let mut found = Vec::new();
    let lead_re = &*LINE_LEAD_RE;
    let block_re = &*BLOCK_START_RE;
    for unit in units {
        if !unit.holds_sentences() {
            continue;
        }
        for pair in unit.sentences.windows(2) {
            let (Some(end_place), Some(start_place)) = (unit.end_place(pair[0].end), unit.place(pair[1].start)) else {
                continue;
            };
            let (end_line, end_column) = (end_place.line(), end_place.offset());
            let (line_number, column) = (start_place.line(), start_place.offset());
            if line_number != end_line || !rows.contains(&line_number) || line_number == 0 || line_number > lines.len()
            {
                continue;
            }
            let line = &lines[line_number - 1];
            // A sentence can open with code or emphasis, which has no place, so step back to the space before it.
            let mut at = line.floor_char_boundary(column);
            while at > 0
                && let Some(before) = line[..at].chars().next_back()
                && !before.is_whitespace()
            {
                at -= before.len_utf8();
            }
            let before_trimmed = line[..at].trim_end();
            let space = before_trimmed.len();
            let lead_str = lead_re.find(line).map_or("", |m| m.as_str());
            if space < end_column || space <= lead_str.len() || block_re.is_match(&line[at..]) {
                continue;
            }
            let marks: String = lead_str.chars().map(|c| if c == '>' || c.is_whitespace() { c } else { ' ' }).collect();
            found.push(Split { line: line_number, space, start: at, marks });
        }
    }
    found
}

/// Computes Markdown reflow and sentence-split edits using a shared Vale pool.
/// It takes the view of the check from `reuse`, or reads it again.
pub(super) fn markdown_edits<'a>(
    ctx: &ReflowContext<'_>,
    found: impl IntoIterator<Item = &'a Finding>,
    reuse: Option<Reuse>,
    vale: &mut ValePool,
) -> Result<Vec<Edit>> {
    let mut view = if let Some(Reuse::Markdown { view }) = reuse {
        view
    } else {
        let seg =
            segment_of_file(ctx.lines, ctx.config.block_patterns(), ctx.config.token_patterns(), ctx.config.tags());
        vale.read_view(&[seg], &ctx.config.terms)?
    };
    let mut reflowed = HashSet::new();
    let kept = inline_directive_lines(&view);
    let mut edits = Vec::new();

    let filter = ctx.config.rule_filter(ctx.path);
    if filter.enabled("LineBreak") {
        lead_free(&mut view.units, ctx.lines);
        let directives = if ctx.config.use_directives {
            let comments = directive_comments(&view);
            suppressions(&comments, comments.keys().copied()).0
        } else {
            Vec::new()
        };
        let suppressed = |rule: &str, line: usize| directives.iter().any(|d| d.applies(rule, line));
        let unbroken = |line: usize| kept.contains(&line) || suppressed("LineBreak", line);
        let one_sentence = filter.enabled("OneSentencePerLine");
        let joined_only = |line: usize| !one_sentence || suppressed("OneSentencePerLine", line);
        for Reflow { first, last, lines: new } in
            md_reflow_runs(ctx.lines, &view.units, width_of(ctx.config), joined_only)
        {
            let hits_layout = (first..=last).any(|n| ctx.layout.contains(&n));
            let hits_unbroken = (first..=last).any(unbroken);
            if hits_layout && !hits_unbroken && first >= 1 && last <= ctx.lines.len() {
                let end = ctx.starts[last - 1] + ctx.lines[last - 1].len();
                edits.push(Edit { start: ctx.starts[first - 1], end, text: new.join(ctx.newline) });
                reflowed.extend(first..=last);
            }
        }
    }

    let rows: HashSet<usize> = found
        .into_iter()
        .filter(|f| f.rule == ONE_SENTENCE_PER_LINE)
        .map(|f| f.line)
        .filter(|n| !reflowed.contains(n) && !kept.contains(n))
        .collect();
    for Split { line: number, space, start, marks } in sentence_splits(ctx.lines, &view.units, &rows) {
        edits.push(Edit {
            start: ctx.starts[number - 1] + space,
            end: ctx.starts[number - 1] + start,
            text: format!("{}{marks}", ctx.newline),
        });
    }
    Ok(edits)
}
