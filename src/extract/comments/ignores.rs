// SPDX-License-Identifier: MIT
//! This module applies configured `block-ignores` and `token-ignores` masks to extracted code comments.

use std::collections::BTreeMap;

use crate::extract::comments::extract::{Comment, group_runs};
use crate::extract::document::{places_of, widen};
use crate::extract::ignores::{IgnorePattern, blank, mask};

/// Maps each byte of `text` to the byte offset in `line` of its character.
/// The search starts at the byte `begin` of `line`.
pub(crate) fn align(text: &str, line: &str, begin: usize) -> Vec<Option<u32>> {
    if text.is_empty() {
        return Vec::new();
    }
    if let Some(rel) = line[begin..].find(text) {
        return places_of(text, begin + rel);
    }
    // The delimiters can split the text of a line, as in `/* one / * two */`, so the search goes word by word.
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

fn apply_edit(comment: &mut Comment, line: Option<&mut String>, new_text: String) {
    if new_text == comment.text {
        return;
    }
    if let Some(line) = line {
        let columns = align(&comment.text, line, comment.after_code.unwrap_or(0));
        let mut edited = String::with_capacity(line.len());
        let mut copied = 0;
        for (at, old_ch) in comment.text.char_indices() {
            let end = at + old_ch.len_utf8();
            if let Some(new) = new_text.get(at..end)
                && new != &comment.text[at..end]
                && let Some(offset) = columns[at].map(widen).filter(|&offset| offset >= copied)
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
    comment.text = new_text;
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
        let joins = |_: &Comment, (_, previous): (usize, &Comment), comment: &Comment| {
            comment.after_code.is_none() && previous.after_code.is_none()
        };
        for block in group_runs(comments, joins) {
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
                if let Some(comment) = comments.get_mut(&number) {
                    apply_edit(comment, lines.get_mut(number - 1), new_line.to_string());
                }
            }
        }
    }

    if !token_patterns.is_empty() {
        for (&number, comment) in comments.iter_mut() {
            let mut byte_spans = Vec::new();
            for pat in token_patterns {
                pat.find_ranges(&comment.text, &mut byte_spans);
            }
            if byte_spans.is_empty() {
                continue;
            }
            let masked = mask(&comment.text, &byte_spans);
            apply_edit(comment, lines.get_mut(number - 1), masked);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extract::ignores::compile_ignore_patterns;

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
                text: "café skip here.".to_string(), marker: "#".to_string(), code: false, after_code: Some(12)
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
            (1, Comment { text: "One; café.".to_string(), marker: "//".to_string(), code: false, after_code: None }),
            (2, Comment { text: "Two; skip.".to_string(), marker: "//".to_string(), code: false, after_code: None }),
            (
                3,
                Comment {
                    text: "@contract max_digits: Value stays.".to_string(),
                    marker: "//".to_string(),
                    code: false,
                    after_code: None,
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
