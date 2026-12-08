// SPDX-License-Identifier: MIT
//! Provides core line wrapping, reflow, and character-index helpers for auto-fixes.

use std::collections::{BTreeSet, HashMap};
use std::sync::OnceLock;

use regex::Regex;

use crate::document::Unit;
use crate::rules::helpers::{ends_with_stop, lines_ending_with_stop};
use crate::text::unit_re;

/// The parts of the lines of a block: what leads the first line, what leads the others, the text, and what ends it.
pub(super) struct Shape {
    pub(super) head: String,
    pub(super) rest: String,
    pub(super) body: Vec<String>,
    pub(super) suffix: String,
}

/// The new lines for the lines `first..=last` of a file.
pub(super) struct Reflow {
    pub(super) first: usize,
    pub(super) last: usize,
    pub(super) lines: Vec<String>,
}

/// A unit with its source lines and the text of each line.
pub(super) struct Block<'a> {
    pub(super) unit: &'a Unit,
    pub(super) numbers: &'a [usize],
    pub(super) raw: &'a [&'a str],
}

pub(super) fn list_item_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"\A\s*(?:[-*]|\d+\.)\s"))
}

pub(super) fn block_start_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        crate::compile_regex(r"\A(?:[-+*](?:[ \t]|\z)|>|#{1,6}(?:[ \t]|\z)|\d{1,9}[.)](?:[ \t]|\z)|[=|<]|`{3}|~{3})")
    })
}

pub(super) fn hard_break_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"(?: {2,}|\\)\z"))
}

pub(super) fn line_starts(text: &str) -> Vec<usize> {
    let mut starts = vec![0];
    for (idx, byte) in text.bytes().enumerate() {
        if byte == b'\n' {
            starts.push(idx + 1);
        }
    }
    starts
}

/// Returns each unit that a reflow can rewrite as a block of lines, with its line numbers.
///
/// Such a unit holds sentences, ends with a stop, covers consecutive lines, and shares no line with another unit.
pub(super) fn single_owner_runs(units: &[Unit]) -> Vec<(&Unit, Vec<usize>)> {
    let numbers: Vec<Vec<usize>> = units.iter().map(Unit::line_numbers).collect();
    let mut owners: HashMap<usize, usize> = HashMap::new();
    for number in numbers.iter().flatten() {
        *owners.entry(*number).or_insert(0) += 1;
    }
    units
        .iter()
        .zip(numbers)
        .filter(|(unit, numbers)| {
            numbers.last().is_some_and(|&last| unit.holds_sentences() && ends_with_stop(unit, last))
                && numbers.windows(2).all(|w| w[1] == w[0] + 1)
                && numbers.iter().all(|n| owners.get(n).copied().unwrap_or(0) <= 1)
        })
        .collect()
}

fn unit_tokens(text: &str) -> Vec<&str> {
    unit_re().find_iter(text).map(|m| m.as_str()).collect()
}

fn wrap(text: &str, starts: &[usize], first: &str, rest: &str, width: usize) -> Vec<String> {
    let mut char_to_byte: Vec<usize> = text.char_indices().map(|(b, _)| b).collect();
    char_to_byte.push(text.len());
    let text_chars = char_to_byte.len() - 1;

    let mut bounds = Vec::with_capacity(starts.len() + 2);
    bounds.push(0usize);
    for &s in starts {
        bounds.push(s.min(text_chars));
    }
    bounds.push(text_chars);

    let mut found = Vec::new();
    let mut prefix = first;
    for pair in bounds.windows(2) {
        let slice = &text[char_to_byte[pair[0]]..char_to_byte[pair[1]]];
        let mut line = String::new();
        for unit in unit_tokens(slice) {
            let joined = if line.is_empty() { unit.to_string() } else { format!("{line} {unit}") };
            if !line.is_empty() && prefix.chars().count() + joined.chars().count() > width {
                found.push(format!("{prefix}{line}"));
                prefix = rest;
                line = unit.to_string();
            } else {
                line = joined;
            }
        }
        if !line.is_empty() {
            found.push(format!("{prefix}{line}"));
            prefix = rest;
        }
    }
    found
}

/// Reflows one sentence-holding `Unit` into wrapped lines under `width`, preserving prefixes and suffix.
pub(super) fn reflow_unit(block: &Block<'_>, shape: Shape, width: usize, split: bool) -> Option<Vec<String>> {
    let Block { unit, numbers, raw } = *block;
    let Shape { head, rest, body, suffix } = shape;
    if body.is_empty() || body.iter().any(|part| part.trim().is_empty()) {
        return None;
    }
    let head_chars = head.chars().count();
    let rest_chars = rest.chars().count();
    let columns: Vec<usize> = body
        .iter()
        .enumerate()
        .map(|(idx, part)| {
            let prefix_chars = if idx == 0 { head_chars } else { rest_chars };
            let lead_ws = part.chars().take_while(|c| c.is_whitespace()).count();
            prefix_chars + lead_ws
        })
        .collect();
    let trimmed_parts: Vec<&str> = body.iter().map(|p| p.trim()).collect();
    let mut offsets = Vec::with_capacity(trimmed_parts.len());
    let mut offset = 0usize;
    offsets.push(offset);
    for part in &trimmed_parts[..trimmed_parts.len() - 1] {
        offset += part.chars().count() + 1;
        offsets.push(offset);
    }
    let joined = trimmed_parts.join(" ");
    let first_word = unit_re().find(&joined).filter(|m| m.start() == 0)?;
    let first_word_chars = first_word.as_str().chars().count();
    if unit.first_column(numbers[0]).saturating_sub(1) > columns[0] + first_word_chars {
        return None;
    }

    let joined_chars: Vec<char> = joined.chars().collect();
    let mut starts = BTreeSet::new();
    for &(start, _) in unit.sentences.get(1..).unwrap_or(&[]) {
        let (number, column) = unit.place(start);
        let index = numbers.iter().position(|&n| n == number)?;
        let Some(mut at) = (offsets[index] + column).checked_sub(1 + columns[index]).filter(|&v| v > 0) else {
            continue;
        };
        // A sentence can open with code, which has no place, so step back to the preceding space.
        while at > 0 && at < joined_chars.len() && !joined_chars[at - 1].is_whitespace() {
            at -= 1;
        }
        if (split || offsets.contains(&at)) && at > 0 {
            starts.insert(at);
        }
    }
    let stops = lines_ending_with_stop(unit);
    for (index, &number) in numbers[..numbers.len() - 1].iter().enumerate() {
        if stops.contains(&number) && offsets[index + 1] > 0 {
            starts.insert(offsets[index + 1]);
        }
    }

    let start_list: Vec<usize> = starts.into_iter().collect();
    let mut new = wrap(&joined, &start_list, &head, &rest, width);
    if !suffix.is_empty() {
        let last_line = new.last_mut()?;
        if last_line.chars().count() + suffix.chars().count() > width {
            return None;
        }
        last_line.push_str(&suffix);
    }
    let mut new_body: Vec<String> = Vec::with_capacity(new.len());
    new_body.push(new[0][head.len()..].to_string());
    for line in &new[1..] {
        new_body.push(line[rest.len()..].to_string());
    }
    if let Some(last) = new_body.last_mut()
        && let Some(stripped) = last.strip_suffix(&suffix)
    {
        *last = stripped.to_string();
    }
    if !new.iter().map(String::as_str).eq(raw.iter().copied())
        && unit_tokens(&joined) == unit_tokens(&new_body.join(" "))
    {
        Some(new)
    } else {
        None
    }
}

pub(super) fn char_range_to_bytes(line: &str, start_char: usize, len_chars: usize) -> Option<(usize, usize)> {
    let start_byte = line.char_indices().nth(start_char).map(|(b, _)| b)?;
    let rest = &line[start_byte..];
    let end_rel = match rest.char_indices().nth(len_chars) {
        Some((rel, _)) => rel,
        None if rest.chars().count() == len_chars => rest.len(),
        None => return None,
    };
    Some((start_byte, start_byte + end_rel))
}
