// SPDX-License-Identifier: MIT
//! The auto-fixes use the core line wrapping, reflow, and character-index helpers of this module.

use std::collections::{BTreeSet, HashMap};
use std::sync::LazyLock;

use regex::Regex;

use crate::extract::document::{Span, Unit};
use crate::extract::text::UNIT_RE;

/// A `Shape` holds the parts of the lines of a block:
/// - what leads the first line
/// - what leads the others
/// - the text
/// - what ends it
pub(super) struct Shape<'a> {
    pub(super) head: String,
    pub(super) rest: String,
    pub(super) body: Vec<&'a str>,
    pub(super) suffix: String,
}

/// A `Reflow` holds the new lines for the lines `first..=last` of a file.
pub(super) struct Reflow {
    pub(super) first: usize,
    pub(super) last: usize,
    pub(super) lines: Vec<String>,
}

/// A `Block` is a unit with its source lines and the text of each line.
pub(super) struct Block<'a> {
    pub(super) unit: &'a Unit,
    pub(super) numbers: &'a [usize],
    pub(super) raw: &'a [&'a str],
}

pub(super) static BLOCK_START_RE: LazyLock<Regex> = LazyLock::new(|| {
    crate::compile_regex(r"\A(?:[-+*](?:[ \t]|\z)|>|#{1,6}(?:[ \t]|\z)|\d{1,9}[.)](?:[ \t]|\z)|[=|<]|`{3}|~{3})")
});

/// Returns each unit that a reflow can rewrite as a block of lines, with its line numbers.
///
/// Such a unit holds sentences, ends with a stop, covers consecutive lines, and shares no line with another unit.
pub(super) fn single_owner_runs(units: &[Unit]) -> Vec<(&Unit, Vec<usize>)> {
    let numbers: Vec<Vec<usize>> = units.iter().map(|unit| unit.line_numbers().collect()).collect();
    let mut owners: HashMap<usize, usize> = HashMap::new();
    for number in numbers.iter().flatten() {
        *owners.entry(*number).or_insert(0) += 1;
    }
    units
        .iter()
        .zip(numbers)
        .filter(|(unit, numbers)| {
            numbers.last().is_some_and(|&last| unit.holds_sentences() && unit.ends_with_stop(last))
                && numbers.windows(2).all(|w| w[1] == w[0] + 1)
                && numbers.iter().all(|n| owners.get(n).copied().unwrap_or(0) <= 1)
        })
        .collect()
}

fn unit_tokens(text: &str) -> Vec<&str> {
    UNIT_RE.find_iter(text).map(|m| m.as_str()).collect()
}

fn wrap(text: &str, starts: &[usize], first: &str, rest: &str, width: usize) -> Vec<String> {
    let mut bounds = Vec::with_capacity(starts.len() + 2);
    bounds.push(0usize);
    for &s in starts {
        bounds.push(text.floor_char_boundary(s));
    }
    bounds.push(text.len());

    let mut found = Vec::new();
    let mut prefix = first;
    let mut prefix_chars = first.chars().count();
    let rest_chars = rest.chars().count();
    for pair in bounds.windows(2) {
        let slice = &text[pair[0]..pair[1]];
        let mut line = String::new();
        let mut line_chars = 0;
        for unit in unit_tokens(slice) {
            let unit_chars = unit.chars().count();
            if line.is_empty() {
                line.push_str(unit);
                line_chars = unit_chars;
            } else if prefix_chars + line_chars + 1 + unit_chars > width {
                found.push(format!("{prefix}{line}"));
                prefix = rest;
                prefix_chars = rest_chars;
                line.clear();
                line.push_str(unit);
                line_chars = unit_chars;
            } else {
                line.push(' ');
                line.push_str(unit);
                line_chars += 1 + unit_chars;
            }
        }
        if !line.is_empty() {
            found.push(format!("{prefix}{line}"));
            prefix = rest;
            prefix_chars = rest_chars;
        }
    }
    found
}

/// Reflows one sentence-holding `Unit` into wrapped lines under `width`, preserving prefixes and suffix.
pub(super) fn reflow_unit(block: &Block<'_>, shape: Shape<'_>, width: usize, split: bool) -> Option<Vec<String>> {
    let Block { unit, numbers, raw } = *block;
    let Shape { head, rest, body, suffix } = shape;
    if body.is_empty() || body.iter().any(|part| part.trim().is_empty()) {
        return None;
    }
    let columns: Vec<usize> = body
        .iter()
        .enumerate()
        .map(|(idx, part)| {
            let prefix = if idx == 0 { head.len() } else { rest.len() };
            prefix + (part.len() - part.trim_start().len())
        })
        .collect();
    let trimmed_parts: Vec<&str> = body.iter().map(|p| p.trim()).collect();
    let mut offsets = Vec::with_capacity(trimmed_parts.len());
    let mut offset = 0usize;
    offsets.push(offset);
    for part in &trimmed_parts[..trimmed_parts.len() - 1] {
        offset += part.len() + 1;
        offsets.push(offset);
    }
    let joined = trimmed_parts.join(" ");
    let first_word = UNIT_RE.find(&joined).filter(|m| m.start() == 0)?;
    // The reflow rewrites no text of the first line that the unit does not cover.
    if unit.first_offset(numbers[0]) > columns[0] + first_word.len() {
        return None;
    }

    let mut starts = BTreeSet::new();
    for &Span { start, .. } in unit.sentences.get(1..).unwrap_or(&[]) {
        let place = unit.place(start)?;
        let (number, column) = (place.line(), place.offset());
        // The numbers of a run are consecutive.
        let index = number.checked_sub(numbers[0]).filter(|&index| index < numbers.len())?;
        let Some(at) = (offsets[index] + column).checked_sub(columns[index]).filter(|&v| v > 0) else {
            continue;
        };
        // A sentence can open with code, which has no place, so step back to the preceding space.
        let mut at = joined.floor_char_boundary(at);
        while at > 0
            && at < joined.len()
            && let Some(before) = joined[..at].chars().next_back()
            && !before.is_whitespace()
        {
            at -= before.len_utf8();
        }
        if (split || offsets.binary_search(&at).is_ok()) && at > 0 {
            starts.insert(at);
        }
    }
    let stops = unit.lines_ending_with_stop();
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
    // The reflow changes only the line breaks, so a new text with other tokens returns `None`.
    if !new.iter().map(String::as_str).eq(raw.iter().copied())
        && unit_tokens(&joined) == unit_tokens(&new_body.join(" "))
    {
        Some(new)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrap_counts_the_characters_of_a_line_and_starts_each_start_on_a_new_line() {
        let text = "Café one two three.";
        assert_eq!(wrap(text, &[], "// ", "// ", 12), ["// Café one", "// two", "// three."]);
        assert_eq!(wrap(text, &[], "// ", "// ", 13), ["// Café one", "// two three."]);
        assert_eq!(wrap(text, &[], "// ", "// ", 14), ["// Café one", "// two three."]);
        assert_eq!(wrap(text, &[], "// ", "// ", 15), ["// Café one two", "// three."]);
        assert_eq!(wrap(text, &[9], "# ", "#  ", 80), ["# Café one", "#  two three."]);
    }
}
