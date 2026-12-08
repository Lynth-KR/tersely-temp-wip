// SPDX-License-Identifier: MIT
//! Computes reflow edits for comment blocks and Python docstrings.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::OnceLock;

use regex::Regex;

use crate::comments::doc_formats::char_to_byte_idx;
use crate::comments::extract::{Comment, comments_of};
use crate::document::{Unit, splitlines};
use crate::engine::classify_source;
use crate::error::Result;
use crate::rules::helpers::ends_with_stop;
use crate::text::{blank_spans, directive_find_ranges};

use crate::vale::ValePool;

use super::reflow::{Shape, list_item_re, reflow_unit};
use super::{Edit, ReflowContext};

fn line_marker_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"\A(?:/{2,}|//!|#+|-{2,}|;+|%+)\z"))
}

fn docstring_open_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r#"\A(\s*)[rRbBuU]?("""|''')"#))
}

fn line_comment_shape(raw: &[String], marker: &str) -> Option<Shape> {
    let pos = raw[0].find(marker)?;
    let lead = format!("{}{} ", &raw[0][..pos], marker);
    let after_lead = raw[0].strip_prefix(&lead)?;
    let mark = list_item_re().find(after_lead).map_or("", |m| m.as_str());
    let rest = format!("{lead}{}", " ".repeat(mark.chars().count()));
    let mut body = vec![after_lead[mark.len()..].to_string()];
    for line in &raw[1..] {
        if let Some(after) = line.strip_prefix(&rest)
            && !after.starts_with(' ')
        {
            body.push(after.to_string());
        } else if !mark.is_empty()
            && let Some(after) = line.strip_prefix(&lead)
            && !after.starts_with(' ')
        {
            body.push(after.to_string());
        } else {
            return None;
        }
    }
    Some((format!("{lead}{mark}"), rest, body, String::new()))
}

fn docstring_shape(raw: &[String]) -> Option<Shape> {
    let opening = docstring_open_re().captures(&raw[0]);
    let indent_bytes = raw[0].len() - raw[0].trim_start().len();
    let indent = &raw[0][..indent_bytes];
    let first = match opening.as_ref().and_then(|caps| caps.get(0)) {
        Some(full) => &raw[0][..full.end()],
        None => indent,
    };
    let rest = if raw.len() > 1 {
        let rest_bytes = raw[1].len() - raw[1].trim_start().len();
        &raw[1][..rest_bytes]
    } else {
        indent
    };
    let mut body = vec![raw[0][first.len()..].to_string()];
    for line in &raw[1..] {
        let after = line.strip_prefix(rest)?;
        if after.starts_with(' ') {
            return None;
        }
        body.push(after.to_string());
    }
    let quote = opening.as_ref().and_then(|caps| caps.get(2)).map_or("\"\"\"", |m| m.as_str());
    let mut suffix = String::new();
    let last_trimmed = body.last()?.trim_end();
    if last_trimmed.ends_with(quote) && (body.len() > 1 || opening.is_none() || !last_trimmed.is_empty()) {
        let stripped = last_trimmed.strip_suffix(quote)?.to_string();
        if let Some(last) = body.last_mut() {
            *last = stripped;
        }
        suffix = quote.to_string();
    }
    if body.concat().contains(quote) {
        return None;
    }
    Some((first.to_string(), rest.to_string(), body, suffix))
}

fn placed_shape(raw: &[String], unit: &Unit, numbers: &[usize], marker: &str) -> Option<Shape> {
    let columns: Vec<usize> = numbers.iter().map(|&n| unit.first_column(n).saturating_sub(1)).collect();
    let col_bytes: Vec<usize> = raw.iter().zip(&columns).map(|(line, &col)| char_to_byte_idx(line, col)).collect();
    let head = raw[0][..col_bytes[0]].to_string();
    let rest = if raw.len() == 1 {
        if unit.tagged {
            return None;
        }
        head.clone()
    } else {
        let prefixes: HashSet<&str> = raw[1..].iter().zip(&col_bytes[1..]).map(|(line, &b)| &line[..b]).collect();
        if prefixes.len() != 1 {
            return None;
        }
        prefixes.into_iter().next()?.to_string()
    };
    let rest_trimmed = rest.trim();
    let allowed = if marker.starts_with("/*") {
        matches!(rest_trimmed, "*" | "")
    } else if marker == "\"\"\"" {
        rest_trimmed.is_empty()
    } else {
        rest_trimmed == marker
    };
    if !allowed {
        return None;
    }
    let end_char = unit.last_column(*numbers.last()?);
    let last_line = raw.last()?;
    let end_byte = char_to_byte_idx(last_line, end_char);
    let suffix = last_line[end_byte..].to_string();
    if !matches!(suffix.trim(), "" | "*/") {
        return None;
    }
    let mut body: Vec<String> = raw.iter().zip(&col_bytes).map(|(line, &b)| line[b..].to_string()).collect();
    let last_col_byte = *col_bytes.last()?;
    if end_byte < last_col_byte {
        return None;
    }
    body.pop();
    body.push(last_line[last_col_byte..end_byte].to_string());
    Some((head, rest, body, suffix))
}

fn comment_reflow_runs(
    lines: &[String],
    comments: &BTreeMap<usize, Comment>,
    units: &[Unit],
    width: usize,
    split: bool,
) -> Vec<(usize, usize, Vec<String>)> {
    let mut found = Vec::new();
    let mut owners: HashMap<usize, usize> = HashMap::new();
    for unit in units {
        for number in unit.line_numbers() {
            *owners.entry(number).or_insert(0) += 1;
        }
    }
    for unit in units {
        let numbers = unit.line_numbers();
        if !unit.holds_sentences() {
            continue;
        }
        let Some(&last_number) = numbers.last() else {
            continue;
        };
        if !ends_with_stop(unit) {
            continue;
        }
        let Some(first) = comments.get(&numbers[0]) else {
            continue;
        };
        if numbers.windows(2).any(|w| w[1] != w[0] + 1) {
            continue;
        }
        if numbers.iter().any(|n| owners.get(n).copied().unwrap_or(0) > 1) {
            continue;
        }
        if numbers.iter().any(|n| comments.get(n).is_none_or(|c| c.marker != first.marker || c.after_code)) {
            continue;
        }
        if numbers.iter().any(|n| !directive_find_ranges(&blank_spans(&comments[n].text)).is_empty()) {
            continue;
        }
        if last_number > lines.len() {
            continue;
        }
        let raw: Vec<String> = numbers.iter().map(|&n| lines[n - 1].clone()).collect();
        let shape = if unit.tagged || matches!(first.marker.as_str(), "/*" | "/**" | "/*!") {
            placed_shape(&raw, unit, &numbers, &first.marker)
        } else if line_marker_re().is_match(&first.marker) {
            line_comment_shape(&raw, &first.marker)
        } else if first.marker == "\"\"\"" {
            docstring_shape(&raw)
        } else {
            None
        };
        if let Some(shape) = shape
            && let Some(new) = reflow_unit(unit, &numbers, &raw, shape, width, split)
        {
            found.push((numbers[0], last_number, new));
        }
    }
    found
}

/// Computes layout edits for comments and Python docstrings using a shared Vale pool.
pub(super) fn comment_edits(ctx: &ReflowContext<'_>, text: &str, vale: &mut ValePool) -> Result<Vec<Edit>> {
    let Some(comments) = comments_of(ctx.kind, text) else {
        return Ok(Vec::new());
    };
    let source = classify_source(ctx.kind, text, ctx.config, comments);
    let view = vale.read_view(&source.classified.segments, &BTreeMap::new())?;
    let split = ctx.config.rule_enabled(ctx.path, "OneSentencePerLine");
    let source_lines: Vec<String> = splitlines(text).into_iter().map(str::to_string).collect();
    let mut edits = Vec::new();
    for (first, last, new) in
        comment_reflow_runs(&source_lines, &source.comments, &view.units, ctx.config.line_length, split)
    {
        if first >= 1 && last <= ctx.lines.len() && (first..=last).any(|n| ctx.layout.contains(&n)) {
            let end = ctx.starts[last - 1] + ctx.lines[last - 1].len();
            edits.push(Edit { start: ctx.starts[first - 1], end, text: new.join(ctx.newline) });
        }
    }
    Ok(edits)
}
