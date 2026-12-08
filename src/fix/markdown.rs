// SPDX-License-Identifier: MIT
//! Computes reflow and sentence-splitting edits for Markdown files.

use std::collections::{HashMap, HashSet};

use crate::comments::doc_formats::char_to_byte_idx;
use crate::config::Config;
use crate::diagnostic::Finding;
use crate::document::{Unit, View};
use crate::error::Result;
use crate::markdown::{directive_comments, inline_directive_lines, lead_free, segment_of_file};
use crate::rules::helpers::ends_with_stop;
use crate::suppress::suppressions;

use crate::vale::ValePool;

use super::reflow::{block_start_re, continuation_lead_re, hard_break_re, line_lead_re, reflow_unit};
use super::{Edit, ReflowContext};

fn width_of(config: &Config) -> usize {
    config.markdown_line_length.unwrap_or(usize::MAX)
}

fn suppressed_lines(view: &View, lines: &[String], config: &Config, rule: &str) -> HashSet<usize> {
    if !config.use_directives {
        return HashSet::new();
    }
    let comments = directive_comments(view);
    let keys: Vec<usize> = comments.keys().copied().collect();
    let (directives, _) = suppressions(&comments, &keys);
    let mut found = HashSet::new();
    for directive in directives {
        if directive.rules.contains(rule) {
            match directive.covers {
                None => found.extend(1..=lines.len()),
                Some(lines_set) => found.extend(lines_set),
            }
        }
    }
    found
}

fn md_reflow_runs(
    lines: &[String],
    units: &[Unit],
    width: usize,
    joined_only: &HashSet<usize>,
) -> Vec<(usize, usize, Vec<String>)> {
    let mut found = Vec::new();
    let mut owners: HashMap<usize, usize> = HashMap::new();
    for unit in units {
        for number in unit.line_numbers() {
            *owners.entry(number).or_insert(0) += 1;
        }
    }
    let hard_re = hard_break_re();
    let lead_re = line_lead_re();
    let cont_re = continuation_lead_re();
    let block_re = block_start_re();

    for unit in units {
        let numbers = unit.line_numbers();
        if !unit.holds_sentences() || unit.tagged {
            continue;
        }
        let Some(&last_number) = numbers.last() else {
            continue;
        };
        if !ends_with_stop(unit) {
            continue;
        }
        if numbers.windows(2).any(|w| w[1] != w[0] + 1)
            || numbers.iter().any(|n| owners.get(n).copied().unwrap_or(0) > 1)
        {
            continue;
        }
        if last_number > lines.len() {
            continue;
        }
        let raw: Vec<String> = numbers.iter().map(|&n| lines[n - 1].clone()).collect();
        if raw[..raw.len() - 1].iter().any(|line| hard_re.is_match(line)) {
            continue;
        }
        let head = lead_re.find(&raw[0]).map_or("", |m| m.as_str()).to_string();
        let rest: String = head.chars().map(|c| if c == '>' || c.is_whitespace() { c } else { ' ' }).collect();
        let rest_chars = rest.chars().count();
        let marks = rest.chars().filter(|&c| c == '>').count();

        let mut shaped = true;
        for line in &raw[1..] {
            let Some(m) = cont_re.find(line) else {
                shaped = false;
                break;
            };
            let matched_chars = line[..m.end()].chars().count();
            if matched_chars < rest_chars {
                shaped = false;
                break;
            }
            let prefix_end = char_to_byte_idx(line, rest_chars);
            if line[..prefix_end].chars().filter(|&c| c == '>').count() != marks {
                shaped = false;
                break;
            }
        }
        if !shaped {
            continue;
        }
        let mut body = Vec::with_capacity(raw.len());
        body.push(raw[0][head.len()..].to_string());
        for line in &raw[1..] {
            let prefix_end = char_to_byte_idx(line, rest_chars);
            body.push(line[prefix_end..].to_string());
        }
        let split = !numbers.iter().any(|n| joined_only.contains(n));
        if let Some(new) = reflow_unit(unit, &numbers, &raw, (head, rest, body, String::new()), width, split) {
            let opens_block = new[1..].iter().any(|line| {
                let start_byte = char_to_byte_idx(line, rest_chars);
                block_re.is_match(&line[start_byte..])
            });
            if !opens_block {
                found.push((numbers[0], last_number, new));
            }
        }
    }
    found
}

fn sentence_splits(lines: &[String], units: &[Unit], rows: &HashSet<usize>) -> Vec<(usize, usize, usize, String)> {
    let mut found = Vec::new();
    let lead_re = line_lead_re();
    let block_re = block_start_re();
    for unit in units {
        if !unit.holds_sentences() {
            continue;
        }
        for pair in unit.sentences.windows(2) {
            let end = pair[0].1;
            let start = pair[1].0;
            let (end_line, end_column) = unit.end_place(end);
            let (line_number, column) = unit.place(start);
            if line_number != end_line || !rows.contains(&line_number) || line_number == 0 || line_number > lines.len()
            {
                continue;
            }
            let line = &lines[line_number - 1];
            let line_chars: Vec<char> = line.chars().collect();
            // A sentence can open with code or emphasis, which has no place, so step back to the space before it.
            let mut at = column.saturating_sub(1).min(line_chars.len());
            while at > 0 && !line_chars[at - 1].is_whitespace() {
                at -= 1;
            }
            let at_byte = char_to_byte_idx(line, at);
            let before_trimmed = line[..at_byte].trim_end();
            let space_bytes = before_trimmed.len();
            let space_chars = before_trimmed.chars().count();
            let lead_str = lead_re.find(line).map_or("", |m| m.as_str());
            let lead_chars = lead_str.chars().count();
            if space_chars < end_column || space_chars <= lead_chars || block_re.is_match(&line[at_byte..]) {
                continue;
            }
            let marks: String = lead_str.chars().map(|c| if c == '>' || c.is_whitespace() { c } else { ' ' }).collect();
            found.push((line_number, space_bytes, at_byte, marks));
        }
    }
    found
}

/// Computes Markdown reflow and sentence-split edits using a shared Vale pool.
pub(super) fn markdown_edits(ctx: &ReflowContext<'_>, found: &[Finding], vale: &mut ValePool) -> Result<Vec<Edit>> {
    let seg = segment_of_file(ctx.lines, &ctx.config.block_ignores, &ctx.config.token_ignores, &ctx.config.tags());
    let mut view = vale.read_view(&[seg], &ctx.config.terms)?;
    let mut reflowed = HashSet::new();
    let kept = inline_directive_lines(&view);
    let mut edits = Vec::new();

    if ctx.config.rule_enabled(ctx.path, "LineBreak") {
        lead_free(&mut view.units, ctx.lines);
        let mut unbroken = suppressed_lines(&view, ctx.lines, ctx.config, "LineBreak");
        unbroken.extend(&kept);
        let joined_only = if ctx.config.rule_enabled(ctx.path, "OneSentencePerLine") {
            suppressed_lines(&view, ctx.lines, ctx.config, "OneSentencePerLine")
        } else {
            (1..=ctx.lines.len()).collect()
        };
        for (first, last, new) in md_reflow_runs(ctx.lines, &view.units, width_of(ctx.config), &joined_only) {
            let hits_layout = (first..=last).any(|n| ctx.layout.contains(&n));
            let hits_unbroken = (first..=last).any(|n| unbroken.contains(&n));
            if hits_layout && !hits_unbroken && first >= 1 && last <= ctx.lines.len() {
                let end = ctx.starts[last - 1] + ctx.lines[last - 1].len();
                edits.push(Edit { start: ctx.starts[first - 1], end, text: new.join(ctx.newline) });
                reflowed.extend(first..=last);
            }
        }
    }

    let rows: HashSet<usize> = found
        .iter()
        .filter(|f| f.rule == "OneSentencePerLine")
        .map(|f| f.line)
        .filter(|n| !reflowed.contains(n) && !kept.contains(n))
        .collect();
    for (number, space, start, marks) in sentence_splits(ctx.lines, &view.units, &rows) {
        edits.push(Edit {
            start: ctx.starts[number - 1] + space,
            end: ctx.starts[number - 1] + start,
            text: format!("{}{marks}", ctx.newline),
        });
    }
    Ok(edits)
}
