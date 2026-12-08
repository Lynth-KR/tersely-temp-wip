// SPDX-License-Identifier: MIT
//! Shared text helpers: lines, characters and columns, inline code spans, and the diff of tokens.

mod directives;
mod tags;

use std::borrow::Cow;
use std::hash::Hash;
use std::sync::LazyLock;

use regex::Regex;
use similar::{Algorithm, DiffTag, capture_diff_slices};

pub(crate) use directives::{
    directive_find_first, directive_find_ranges, directive_match_start, directive_strip_all, is_tool_marker,
};
pub(crate) use tags::{DocTag, TagKind, Tags, label_of, match_tag, tag_of};

/// Returns the 1-based new line number of each non-equal opcode between `old` and `new`.
pub(crate) fn differences<T: Eq + Hash + Ord>(old: &[(usize, T)], new: &[(usize, T)]) -> Vec<usize> {
    let old_vals: Vec<&T> = old.iter().map(|(_, token)| token).collect();
    let new_vals: Vec<&T> = new.iter().map(|(_, token)| token).collect();
    capture_diff_slices(Algorithm::RawMyers, &old_vals, &new_vals)
        .into_iter()
        .filter(|op| op.tag() != DiffTag::Equal)
        .map(|op| if new.is_empty() { 1 } else { new[op.new_range().start.min(new.len() - 1)].0 })
        .collect()
}

/// Splits `text` into its lines, with the byte offset where each line starts.
///
/// A line ends at `\n`, and a `\r` right before that `\n` belongs to the ending.
/// A lone `\r` is a character of its line.
/// This is how git and tree-sitter count lines, so every line number of Tersely follows it.
pub(crate) fn lines_with_starts(text: &str) -> (Vec<&str>, Vec<usize>) {
    let mut lines = Vec::new();
    let mut starts = Vec::new();
    let mut start = 0;
    for raw in text.split_inclusive('\n') {
        starts.push(start);
        start += raw.len();
        let line = raw.strip_suffix('\n').map_or(raw, |body| body.strip_suffix('\r').unwrap_or(body));
        lines.push(line);
    }
    (lines, starts)
}

/// Matches what leads the first line of a Markdown block: indentation, quote marks and a list marker.
pub(crate) static LINE_LEAD_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::compile_regex(r"\A[ \t]*(?:>[ \t]?)*(?:(?:[-*+]|\d{1,9}[.)])[ \t]+(?:\[[ xX]\][ \t]+)?)?"));

/// Matches what leads each later line of a Markdown block: indentation and quote marks.
pub(crate) static CONTINUATION_LEAD_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::compile_regex(r"\A[ \t]*(?:>[ \t]?)*[ \t]*"));

static LICENSE_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::compile_regex(r"SPDX-License-Identifier:|SPDX-FileCopyrightText:|REUSE-Ignore(Start|End)"));

static SPAN_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"`[^`]*`"));

static CODE_LIKE_RE: LazyLock<Regex> = LazyLock::new(|| {
    crate::compile_regex(
        r"[{}]\s*\z|\)\s*;\s*\z|\A\s*(?:fn|pub fn|def|let mut|#include|from \S+ import)\s|\A\s*import \w+\z",
    )
});

pub(crate) static LIST_ITEM_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"\A\s*(?:[-*]|\d+\.)\s"));

/// Matches whitespace-delimited words or unsplit backtick code spans.
pub(crate) static UNIT_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"(?:[^\s`]|`[^`]*`?)+"));

static WORDS_ALPHA_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"[A-Za-z]{2,}"));

/// Returns the UTF-8 byte offset of character `char_idx` in `text`, or the length of `text` past its last character.
pub(crate) fn byte_of_char(text: &str, char_idx: usize) -> usize {
    if char_idx == 0 {
        return 0;
    }
    text.char_indices().nth(char_idx).map_or(text.len(), |(byte, _)| byte)
}

/// Sorts `items` and drops the repeats.
pub(crate) fn sorted_unique<T: Ord>(mut items: Vec<T>) -> Vec<T> {
    items.sort_unstable();
    items.dedup();
    items
}

/// Returns the byte range of the `len_chars` characters of `line` from character `start_char`, or `None` when it is not
/// inside `line`.
pub(crate) fn char_range_to_bytes(line: &str, start_char: usize, len_chars: usize) -> Option<(usize, usize)> {
    let end_char = start_char.checked_add(len_chars)?;
    let mut start = None;
    let mut count = 0;
    for (index, (byte, _)) in line.char_indices().enumerate() {
        if index == start_char {
            start = Some(byte);
        }
        if index == end_char {
            return start.map(|start| (start, byte));
        }
        count = index + 1;
    }
    if end_char == count { start.map(|start| (start, line.len())) } else { None }
}

/// Returns the 1-based character column of the byte `offset` in `line`.
/// The offset can lie past the end of `line`.
/// A finding reports this column, which counts characters.
pub(crate) fn char_column(line: &str, offset: usize) -> usize {
    let end = line.floor_char_boundary(offset);
    line[..end].chars().count() + offset.saturating_sub(line.len()) + 1
}

/// Returns UTF-8 byte `(start, end)` ranges of inline backtick spans in `text`.
pub(crate) fn span_ranges(text: &str) -> Vec<(usize, usize)> {
    SPAN_RE.find_iter(text).map(|m| (m.start(), m.end())).collect()
}

/// Replaces inline backtick spans in `text` with spaces of matching byte length.
pub(crate) fn blank_spans(text: &str) -> String {
    SPAN_RE.replace_all(text, |caps: &regex::Captures<'_>| " ".repeat(caps[0].len())).into_owned()
}

/// Replaces inline backtick spans in `text` with ` CODE ` placeholders.
pub(crate) fn replace_spans_with_code(text: &str) -> Cow<'_, str> {
    SPAN_RE.replace_all(text, " CODE ")
}

/// Reports whether `text` contains a REUSE license or copyright marker.
pub(crate) fn is_license(text: &str) -> bool {
    LICENSE_RE.is_match(text)
}

/// Reports whether `text` matches a commented-out code line outside backtick spans.
pub(crate) fn is_code_like(text: &str) -> bool {
    let clean = replace_spans_with_code(text);
    CODE_LIKE_RE.is_match(&clean)
}

/// Reports whether `text` opens with a bullet or numbered list marker.
pub(crate) fn is_list_item(text: &str) -> bool {
    LIST_ITEM_RE.is_match(text)
}

/// Reports whether `text` holds at least three alphabetic words of two or more letters.
pub(crate) fn has_words(text: &str) -> bool {
    WORDS_ALPHA_RE.find_iter(text).count() >= 3
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn differences_give_the_new_line_of_each_edit() {
        let old = [(1, "a"), (2, "b"), (3, "c")];
        assert_eq!(differences(&old, &old), Vec::<usize>::new());
        assert_eq!(differences(&old, &[(1, "a"), (2, "x"), (3, "c")]), vec![2]);
        assert_eq!(differences(&old, &[(1, "a"), (2, "c"), (5, "d")]), vec![2, 5]);
        assert_eq!(differences(&old, &[]), vec![1]);
    }

    #[test]
    fn a_line_ends_at_a_line_feed_and_a_lone_carriage_return_stays() {
        for text in ["", "a", "a\n", "a\r\nb", "a\rb\nc", "a\r", "\n\n", "a\r\n\r\n"] {
            let (lines, starts) = lines_with_starts(text);
            assert_eq!(lines, text.lines().collect::<Vec<_>>(), "{text:?}");
            assert_eq!(lines.len(), starts.len());
            for (line, &start) in lines.iter().zip(&starts) {
                assert!(text[start..].starts_with(line), "{text:?}");
            }
        }
        assert_eq!(lines_with_starts("a\rb\nc"), (vec!["a\rb", "c"], vec![0, 4]));
        assert_eq!(lines_with_starts("a\r\nb"), (vec!["a", "b"], vec![0, 3]));
        assert_eq!(lines_with_starts(""), (vec![], vec![]));
    }

    #[test]
    fn char_column_counts_the_characters_before_a_byte_offset() {
        assert_eq!(char_column("a\u{e9}\u{20ac}b", 0), 1);
        assert_eq!(char_column("a\u{e9}\u{20ac}b", 3), 3);
        assert_eq!(char_column("a\u{e9}\u{20ac}b", 6), 4);
        assert_eq!(char_column("a\u{e9}\u{20ac}b", 7), 5);
        assert_eq!(char_column("a\u{e9}\u{20ac}b", 9), 7);
    }

    #[test]
    fn byte_of_char_counts_characters_and_stops_at_the_end() {
        assert_eq!(byte_of_char("aé b", 0), 0);
        assert_eq!(byte_of_char("aé b", 2), 3);
        assert_eq!(byte_of_char("aé b", 4), 5);
        assert_eq!(byte_of_char("aé b", 9), 5);
    }

    #[test]
    fn sorted_unique_orders_and_drops_repeats() {
        assert_eq!(sorted_unique(vec![3, 1, 3, 2, 1]), [1, 2, 3]);
    }

    #[test]
    fn char_range_to_bytes_maps_characters_and_rejects_a_range_outside_the_line() {
        assert_eq!(char_range_to_bytes("aé b", 1, 2), Some((1, 4)));
        assert_eq!(char_range_to_bytes("aé b", 0, 4), Some((0, 5)));
        assert_eq!(char_range_to_bytes("aé b", 3, 1), Some((4, 5)));
        assert_eq!(char_range_to_bytes("aé b", 1, 0), Some((1, 1)));
        assert_eq!(char_range_to_bytes("aé b", 3, 2), None);
        assert_eq!(char_range_to_bytes("aé b", 4, 0), None);
        assert_eq!(char_range_to_bytes("", 0, 0), None);
        assert_eq!(char_range_to_bytes("ab", usize::MAX, 2), None);
    }

    #[test]
    fn code_like_text_and_blank_spans_work() {
        assert!(is_code_like("fn foo() {"));
        assert!(!is_code_like("Mention `fn foo() {` in prose."));
        assert_eq!(blank_spans("a `bc` d"), "a      d");
    }
}
