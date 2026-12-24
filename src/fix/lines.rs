// SPDX-License-Identifier: MIT
//! This module splits the text of a file into lines with the byte offset where each line starts.

use crate::text::position::{ByteOffset, SourceFile};

/// This struct contains the lines of a file and the byte offset where each line starts.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct TextLines<'a> {
    pub(super) lines: Vec<&'a str>,
    pub(super) line_starts: Vec<ByteOffset<SourceFile>>,
}

impl<'a> TextLines<'a> {
    /// Splits `text` into its lines, with the byte offset where each line starts.
    ///
    /// A line ends at `\r\n` or `\n`, and a lone `\r` is a character of its line.
    /// This is how git and tree-sitter count lines, so every line number of Tersely follows it.
    #[must_use]
    pub(super) fn of(text: &'a str) -> Self {
        let mut lines = Vec::new();
        let mut line_starts = Vec::new();
        let mut next_start = ByteOffset::ZERO;
        for line_with_ending in text.split_inclusive('\n') {
            line_starts.push(next_start);
            next_start += line_with_ending.len();
            let line = line_with_ending
                .strip_suffix("\r\n")
                .or_else(|| line_with_ending.strip_suffix('\n'))
                .unwrap_or(line_with_ending);
            lines.push(line);
        }
        Self { lines, line_starts }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_ends_at_a_line_feed_and_a_lone_carriage_return_stays() {
        for text in ["", "a", "a\n", "a\r\nb", "a\rb\nc", "a\r", "\n\n", "a\r\n\r\n"] {
            let TextLines { lines, line_starts } = TextLines::of(text);
            assert_eq!(lines, text.lines().collect::<Vec<_>>(), "{text:?}");
            assert_eq!(lines.len(), line_starts.len());
            for (line, &start) in lines.iter().zip(&line_starts) {
                assert!(text[start.get()..].starts_with(line), "{text:?}");
            }
        }
        assert_eq!(
            TextLines::of("a\rb\nc"),
            TextLines { lines: vec!["a\rb", "c"], line_starts: vec![ByteOffset::ZERO, ByteOffset::new(4)] }
        );
        assert_eq!(
            TextLines::of("a\r\nb"),
            TextLines { lines: vec!["a", "b"], line_starts: vec![ByteOffset::ZERO, ByteOffset::new(3)] }
        );
        assert_eq!(TextLines::of(""), TextLines { lines: vec![], line_starts: vec![] });
    }
}
