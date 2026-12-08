// SPDX-License-Identifier: MIT
//! Computes reflow edits for comment blocks and Python docstrings.

use std::collections::{BTreeMap, HashSet};
use std::sync::LazyLock;

use regex::Regex;

use crate::comments::extract::{Comment, DOCSTRING, comments_of, is_c_block};
use crate::document::Unit;
use crate::engine::{Reuse, classify_source};
use crate::error::Result;
use crate::rules::helpers::LINE_MARKER_RE;
use crate::text::{LIST_ITEM_RE, blank_spans, directive_find_ranges};

use crate::vale::ValePool;

use super::reflow::{Block, Reflow, Shape, reflow_unit, single_owner_runs};
use super::{Edit, ReflowContext};

static DOCSTRING_OPEN_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r#"\A(\s*)[rRbBuU]?("""|''')"#));

fn line_comment_shape(raw: &[&str], marker: &str) -> Option<Shape> {
    let pos = raw[0].find(marker)?;
    let lead = format!("{}{} ", &raw[0][..pos], marker);
    let after_lead = raw[0].strip_prefix(&lead)?;
    let mark = LIST_ITEM_RE.find(after_lead).map_or("", |m| m.as_str());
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
    Some(Shape { head: format!("{lead}{mark}"), rest, body, suffix: String::new() })
}

fn docstring_shape(raw: &[&str]) -> Option<Shape> {
    let opening = DOCSTRING_OPEN_RE.captures(raw[0]);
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
    Some(Shape { head: first.to_string(), rest: rest.to_string(), body, suffix })
}

fn placed_shape(raw: &[&str], unit: &Unit, numbers: &[usize], marker: &str) -> Option<Shape> {
    let col_bytes: Vec<usize> =
        raw.iter().zip(numbers).map(|(line, &n)| line.floor_char_boundary(unit.first_offset(n))).collect();
    let head = raw[0][..col_bytes[0]].to_string();
    let rest = if raw.len() == 1 {
        if unit.tag.is_tagged() {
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
    let allowed = if is_c_block(marker) {
        matches!(rest_trimmed, "*" | "")
    } else if marker == DOCSTRING {
        rest_trimmed.is_empty()
    } else {
        rest_trimmed == marker
    };
    if !allowed {
        return None;
    }
    let last_line = raw.last()?;
    let end_byte = last_line.floor_char_boundary(unit.end_offset(*numbers.last()?));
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
    Some(Shape { head, rest, body, suffix })
}

fn comment_reflow_runs(
    lines: &[String],
    comments: &BTreeMap<usize, Comment>,
    units: &[Unit],
    width: usize,
    split: bool,
) -> Vec<Reflow> {
    let mut found = Vec::new();
    for (unit, numbers) in single_owner_runs(units) {
        let last_number = numbers[numbers.len() - 1];
        let Some(first) = comments.get(&numbers[0]) else {
            continue;
        };
        if numbers.iter().any(|n| comments.get(n).is_none_or(|c| c.marker != first.marker || c.after_code.is_some())) {
            continue;
        }
        if numbers.iter().any(|n| !directive_find_ranges(&blank_spans(&comments[n].text)).is_empty()) {
            continue;
        }
        if last_number > lines.len() {
            continue;
        }
        let raw: Vec<&str> = numbers.iter().map(|&n| lines[n - 1].as_str()).collect();
        let shape = if unit.tag.is_tagged() || first.is_c_block() {
            placed_shape(&raw, unit, &numbers, &first.marker)
        } else if LINE_MARKER_RE.is_match(&first.marker) {
            line_comment_shape(&raw, &first.marker)
        } else if first.is_docstring() {
            docstring_shape(&raw)
        } else {
            None
        };
        if let Some(shape) = shape
            && let Some(new) = reflow_unit(&Block { unit, numbers: &numbers, raw: &raw }, shape, width, split)
        {
            found.push(Reflow { first: numbers[0], last: last_number, lines: new });
        }
    }
    found
}

/// Computes layout edits for comments and Python docstrings using a shared Vale pool.
/// It takes the source and the view of the check from `reuse`, or reads them again.
pub(super) fn comment_edits(
    ctx: &ReflowContext<'_>,
    text: &str,
    reuse: Option<Reuse>,
    vale: &mut ValePool,
) -> Result<Vec<Edit>> {
    let (source, view) = if let Some(Reuse::Code { source, view }) = reuse {
        (source, view)
    } else {
        let Some(comments) = comments_of(ctx.kind, text) else {
            return Ok(Vec::new());
        };
        let source = classify_source(ctx.kind, text, ctx.config, comments);
        let view = vale.read_view(&source.classified.segments, &BTreeMap::new())?;
        (source, view)
    };
    let split = ctx.config.rule_filter(ctx.path).enabled("OneSentencePerLine");
    let mut edits = Vec::new();
    for Reflow { first, last, lines: new } in
        comment_reflow_runs(ctx.lines, &source.comments, &view.units, ctx.config.line_length, split)
    {
        if first >= 1 && last <= ctx.lines.len() && (first..=last).any(|n| ctx.layout.contains(&n)) {
            let end = ctx.starts[last - 1] + ctx.lines[last - 1].len();
            edits.push(Edit { start: ctx.starts[first - 1], end, text: new.join(ctx.newline) });
        }
    }
    Ok(edits)
}
