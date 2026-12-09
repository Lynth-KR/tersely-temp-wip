// SPDX-License-Identifier: MIT
//! Holds small helpers that the modules of Tersely share.

use std::sync::LazyLock;

use regex::Regex;

static WORDS_ALPHA_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"[A-Za-z]{2,}"));

static WORD_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"[\p{L}\p{N}_*]"));

/// Returns `items` sorted, without the repeats.
pub(crate) fn sorted_unique<T: Ord>(mut items: Vec<T>) -> Vec<T> {
    items.sort_unstable();
    items.dedup();
    items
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

/// Reports whether `text` holds at least three alphabetic words of two or more letters.
pub(crate) fn has_words(text: &str) -> bool {
    WORDS_ALPHA_RE.find_iter(text).count() >= 3
}

pub(crate) fn sentence_words(text: &str) -> usize {
    let re = &*WORD_RE;
    text.split_whitespace()
        .filter(|word| {
            // An ASCII word needs no Unicode regex, so a scan of its bytes is enough.
            if word.is_ascii() {
                word.bytes().any(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'*')
            } else {
                re.is_match(word)
            }
        })
        .count()
}

/// This pattern matches whitespace-delimited words or unsplit backtick code spans.
pub(crate) static UNIT_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"(?:[^\s`]|`[^`]*`?)+"));

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sorted_unique_orders_and_drops_repeats() {
        assert_eq!(sorted_unique(vec![3, 1, 3, 2, 1]), [1, 2, 3]);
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
    fn sentence_words_counts_unicode_word_tokens() {
        assert_eq!(sentence_words("one two * three."), 4);
        assert_eq!(sentence_words("value is ½ plus ⁰ and ¹."), 7);
        assert_eq!(sentence_words("foo া bar"), 2);
        assert_eq!(sentence_words("--- !? ()"), 0);
    }
}
