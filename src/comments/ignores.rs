// SPDX-License-Identifier: MIT
//! Applies configured `block-ignores` and `token-ignores` masks to extracted code comments.

use std::collections::BTreeMap;

use crate::comments::extract::Comment;
use crate::document::byte_spans_to_char;
use crate::ignores::{blank, compile_ignore_patterns, mask};

fn byte_of_char(text: &str, char_idx: usize) -> usize {
    if char_idx == 0 {
        return 0;
    }
    text.char_indices().nth(char_idx).map_or(text.len(), |(byte, _)| byte)
}

/// Maps each character of `text` to its 0-based character column in `line` starting from `begin`.
pub(crate) fn align(text: &str, line: &str, begin: usize) -> Vec<Option<usize>> {
    let text_chars = text.chars().count();
    if text_chars == 0 {
        return Vec::new();
    }
    let begin_byte = byte_of_char(line, begin);
    if let Some(rel) = line[begin_byte..].find(text) {
        let start = begin + line[begin_byte..begin_byte + rel].chars().count();
        return (start..start + text_chars).map(Some).collect();
    }
    let mut columns = vec![None; text_chars];
    let mut pos_char = begin;
    let mut pos_byte = begin_byte;
    let mut in_word = false;
    let mut word_start_byte = 0usize;
    let mut word_start_char = 0usize;
    let mut word_chars = 0usize;

    let mut match_word = |word: &str, w_start_char: usize, w_chars: usize| {
        if let Some(rel) = line[pos_byte..].find(word) {
            let found_char = pos_char + line[pos_byte..pos_byte + rel].chars().count();
            for offset in 0..w_chars {
                columns[w_start_char + offset] = Some(found_char + offset);
            }
            pos_char = found_char + w_chars;
            pos_byte += rel + word.len();
        }
    };

    for (char_idx, (byte_idx, ch)) in text.char_indices().enumerate() {
        if ch.is_whitespace() {
            if in_word {
                match_word(&text[word_start_byte..byte_idx], word_start_char, word_chars);
                in_word = false;
            }
        } else if !in_word {
            in_word = true;
            word_start_byte = byte_idx;
            word_start_char = char_idx;
            word_chars = 1;
        } else {
            word_chars += 1;
        }
    }
    if in_word {
        match_word(&text[word_start_byte..], word_start_char, word_chars);
    }
    columns
}

fn blocks(comments: &BTreeMap<usize, Comment>) -> Vec<Vec<usize>> {
    let mut found: Vec<Vec<usize>> = Vec::new();
    for (&number, comment) in comments {
        if comment.after_code {
            found.push(vec![number]);
        } else if let Some(last_block) = found.last_mut()
            && let Some(&last) = last_block.last()
            && last + 1 == number
            && !comments[&last].after_code
        {
            last_block.push(number);
        } else {
            found.push(vec![number]);
        }
    }
    found
}

fn apply_edit(comments: &mut BTreeMap<usize, Comment>, lines: &mut [String], number: usize, new_text: String) {
    let Some(old_text) = comments.get(&number).map(|c| c.text.clone()) else {
        return;
    };
    if new_text == old_text {
        return;
    }
    let Some(comment) = comments.get(&number) else {
        return;
    };
    let begin = if comment.after_code { comment.column } else { 0 };
    if let Some(line) = lines.get_mut(number - 1) {
        let columns = align(&old_text, line, begin);
        let mut line_chars: Vec<char> = line.chars().collect();
        for ((col, old_ch), new_ch) in columns.into_iter().zip(old_text.chars()).zip(new_text.chars()) {
            if old_ch != new_ch
                && let Some(idx) = col
                && idx < line_chars.len()
            {
                line_chars[idx] = new_ch;
            }
        }
        *line = line_chars.into_iter().collect();
    }
    if let Some(comment) = comments.get_mut(&number) {
        comment.text = new_text;
    }
}

/// Blanks `block_ignores` across contiguous comment blocks and masks `token_ignores` within each comment line.
pub(crate) fn blank_ignored(
    comments: &mut BTreeMap<usize, Comment>,
    lines: &mut [String],
    block_ignores: &[String],
    token_ignores: &[String],
) {
    let block_patterns = compile_ignore_patterns(block_ignores);
    let token_patterns = compile_ignore_patterns(token_ignores);
    if block_patterns.is_empty() && token_patterns.is_empty() {
        return;
    }

    if !block_patterns.is_empty() {
        for block in blocks(comments) {
            let joined: String = block.iter().map(|n| comments[n].text.as_str()).collect::<Vec<_>>().join("\n");
            let mut byte_spans = Vec::new();
            for pat in &block_patterns {
                pat.find_ranges(&joined, &mut byte_spans);
            }
            if byte_spans.is_empty() {
                continue;
            }
            let char_spans = byte_spans_to_char(&joined, &byte_spans);
            let blanked = blank(&joined, &char_spans);
            for (&number, new_line) in block.iter().zip(blanked.split('\n')) {
                apply_edit(comments, lines, number, new_line.to_string());
            }
        }
    }

    if !token_patterns.is_empty() {
        let numbers: Vec<usize> = comments.keys().copied().collect();
        for number in numbers {
            let text = &comments[&number].text;
            let mut byte_spans = Vec::new();
            for pat in &token_patterns {
                pat.find_ranges(text, &mut byte_spans);
            }
            if byte_spans.is_empty() {
                continue;
            }
            let char_spans = byte_spans_to_char(text, &byte_spans);
            let masked = mask(text, &char_spans);
            apply_edit(comments, lines, number, masked);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn align_uses_unicode_char_indices() {
        let line = "const char* s = \"café\"; // café note.";
        let cols = align("café note.", line, 24);
        assert_eq!(cols, (27..37).map(Some).collect::<Vec<_>>());

        let split_cols = align("one two", "/* one\n * two */", 0);
        assert_eq!(split_cols, vec![Some(3), Some(4), Some(5), None, Some(10), Some(11), Some(12)]);
    }

    #[test]
    fn blank_ignored_updates_lines_and_comments_preserving_length() {
        let mut lines = vec!["x = \"skip\"  # café skip here.".to_string()];
        let mut comments = BTreeMap::from([(
            1,
            Comment {
                text: "café skip here.".to_string(),
                marker: "#".to_string(),
                code: false,
                after_code: true,
                column: 12,
            },
        )]);
        blank_ignored(&mut comments, &mut lines, &[], &["skip".to_string()]);
        assert_eq!(lines[0], "x = \"skip\"  # café `__` here.");
        assert_eq!(comments[&1].text, "café `__` here.");
    }

    #[test]
    fn block_ignores_with_dotall_and_lookaround_token_ignores() {
        let mut lines = vec![
            "// One; café.".to_string(),
            "// Two; skip.".to_string(),
            "// @contract max_digits: Value stays.".to_string(),
        ];
        let mut comments = BTreeMap::from([
            (
                1,
                Comment {
                    text: "One; café.".to_string(),
                    marker: "//".to_string(),
                    code: false,
                    after_code: false,
                    column: 0,
                },
            ),
            (
                2,
                Comment {
                    text: "Two; skip.".to_string(),
                    marker: "//".to_string(),
                    code: false,
                    after_code: false,
                    column: 0,
                },
            ),
            (
                3,
                Comment {
                    text: "@contract max_digits: Value stays.".to_string(),
                    marker: "//".to_string(),
                    code: false,
                    after_code: false,
                    column: 0,
                },
            ),
        ]);
        blank_ignored(
            &mut comments,
            &mut lines,
            &[r"(?s)café.*skip\.".to_string()],
            &[r"(?<=@contract )\S+:?".to_string()],
        );
        assert_eq!(comments[&1].text, "One;      ");
        assert_eq!(comments[&2].text, "          ");
        assert_eq!(comments[&3].text, "@contract `_________` Value stays.");
        assert_eq!(lines[2], "// @contract `_________` Value stays.");
    }
}
