// SPDX-License-Identifier: MIT
//! Applies configured `block-ignores` and `token-ignores` masks to extracted code comments.

use std::collections::BTreeMap;

use crate::comments::extract::Comment;
use crate::document::places_of;
use crate::ignores::{IgnorePattern, blank, mask};

/// Maps each byte of `text` to the byte offset in `line` of its character.
/// The search starts at the byte `begin` of `line`.
pub(crate) fn align(text: &str, line: &str, begin: usize) -> Vec<Option<usize>> {
    if text.is_empty() {
        return Vec::new();
    }
    if let Some(rel) = line[begin..].find(text) {
        return places_of(text, begin + rel);
    }
    let mut columns = vec![None; text.len()];
    let mut pos = begin;
    let mut word_start: Option<usize> = None;

    let mut match_word = |at: usize, word: &str| {
        if let Some(rel) = line[pos..].find(word) {
            columns[at..at + word.len()].copy_from_slice(&places_of(word, pos + rel));
            pos += rel + word.len();
        }
    };

    for (at, ch) in text.char_indices() {
        if ch.is_whitespace() {
            if let Some(start) = word_start.take() {
                match_word(start, &text[start..at]);
            }
        } else if word_start.is_none() {
            word_start = Some(at);
        }
    }
    if let Some(start) = word_start {
        match_word(start, &text[start..]);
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
        let mut edited = String::with_capacity(line.len());
        let mut copied = 0;
        for (at, old_ch) in old_text.char_indices() {
            let end = at + old_ch.len_utf8();
            if let Some(new) = new_text.get(at..end)
                && new != &old_text[at..end]
                && let Some(offset) = columns[at].filter(|&offset| offset >= copied)
                && line.get(offset..offset + new.len()).is_some()
            {
                edited.push_str(&line[copied..offset]);
                edited.push_str(new);
                copied = offset + new.len();
            }
        }
        edited.push_str(&line[copied..]);
        *line = edited;
    }
    if let Some(comment) = comments.get_mut(&number) {
        comment.text = new_text;
    }
}

/// Blanks `block_ignores` across contiguous comment blocks and masks `token_ignores` within each comment line.
pub(crate) fn blank_ignored(
    comments: &mut BTreeMap<usize, Comment>,
    lines: &mut [String],
    block_patterns: &[IgnorePattern],
    token_patterns: &[IgnorePattern],
) {
    if block_patterns.is_empty() && token_patterns.is_empty() {
        return;
    }

    if !block_patterns.is_empty() {
        for block in blocks(comments) {
            let joined: String = block.iter().map(|n| comments[n].text.as_str()).collect::<Vec<_>>().join("\n");
            let mut byte_spans = Vec::new();
            for pat in block_patterns {
                pat.find_ranges(&joined, &mut byte_spans);
            }
            if byte_spans.is_empty() {
                continue;
            }
            let blanked = blank(&joined, &byte_spans);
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
            for pat in token_patterns {
                pat.find_ranges(text, &mut byte_spans);
            }
            if byte_spans.is_empty() {
                continue;
            }
            let masked = mask(text, &byte_spans);
            apply_edit(comments, lines, number, masked);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ignores::compile_ignore_patterns;

    #[test]
    fn align_uses_unicode_char_indices() {
        let line = "const char* s = \"café\"; // café note.";
        let cols = align("café note.", line, 25);
        assert_eq!(cols, places_of("café note.", 28));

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
        blank_ignored(&mut comments, &mut lines, &[], &compile_ignore_patterns(&["skip".to_string()]));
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
            &compile_ignore_patterns(&[r"(?s)café.*skip\.".to_string()]),
            &compile_ignore_patterns(&[r"(?<=@contract )\S+:?".to_string()]),
        );
        // A blanked character keeps its byte width, so a byte offset in the text is an offset in the line.
        assert_eq!(comments[&1].text, "One;       ");
        assert_eq!(comments[&1].text.len(), "One; café.".len());
        assert_eq!(lines[0], "// One;       ");
        assert_eq!(comments[&2].text, "          ");
        assert_eq!(comments[&3].text, "@contract `_________` Value stays.");
        assert_eq!(lines[2], "// @contract `_________` Value stays.");
    }
}
