// SPDX-License-Identifier: MIT
//! This module counts and matches the words of a text, and finds the text that a line break cannot split.

use std::sync::LazyLock;

use regex::Regex;

static ALPHABETIC_WORD_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"[A-Za-z]{2,}"));

/// Reports whether `text` contains at least three alphabetic words of two or more letters.
#[must_use]
pub(crate) fn has_three_alphabetic_words(text: &str) -> bool {
    ALPHABETIC_WORD_RE.find_iter(text).count() >= 3
}

static WORD_CHAR_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"[\p{L}\p{N}_*]"));

/// Returns the count of the words of `text` that contain a letter, a digit, `_` or `*`.
#[must_use]
pub(crate) fn word_count(text: &str) -> usize {
    text.split_whitespace()
        .filter(|word| {
            // An ASCII word needs no Unicode regex, so a scan of its bytes is enough.
            if word.is_ascii() {
                word.bytes().any(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'*')
            } else {
                WORD_CHAR_RE.is_match(word)
            }
        })
        .count()
}

/// This pattern matches a word between blanks, and it retains a code span in backticks as one word.
pub(crate) static WORD_OR_CODE_SPAN_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::compile_regex(r"(?:[^\s`]|`[^`]*`?)+"));

/// Returns the start of `text` up to the first single blank between two words.
/// An author can break the line at such a blank.
/// A line break is one blank, so a wider gap between two words stays inside the result.
/// Such a gap can be in a code span, in the target of a link or in an aligned text, where its width counts.
pub(crate) fn first_unbreakable_text(text: &str) -> &str {
    let mut words = WORD_OR_CODE_SPAN_RE.find_iter(text);
    let Some(first_word) = words.next() else {
        return "";
    };
    let mut text_end = first_word.end();
    for word in words {
        if text[text_end..word.start()] == *" " {
            break;
        }
        text_end = word.end();
    }
    &text[first_word.start()..text_end]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_gap_wider_than_one_blank_stays_inside_the_first_unbreakable_text() {
        for (text, unbreakable_text) in
            [(" One two", "One"), ("``a  b``. Two", "``a  b``."), ("two\tthree four", "two\tthree"), (" ", "")]
        {
            assert_eq!(first_unbreakable_text(text), unbreakable_text);
        }
    }

    #[test]
    fn has_three_alphabetic_words_requires_three_alphabetic_words() {
        assert!(has_three_alphabetic_words("The URL exceeds the limit."));
        assert!(!has_three_alphabetic_words("a b c"));
        assert!(!has_three_alphabetic_words("two words"));
    }

    #[test]
    fn word_count_counts_a_star_and_skips_a_word_of_only_punctuation_or_marks() {
        assert_eq!(word_count("one two * three."), 4);
        assert_eq!(word_count("value is ½ plus ⁰ and ¹."), 7);
        assert_eq!(word_count("foo া bar"), 2);
        assert_eq!(word_count("--- !? ()"), 0);
    }
}
