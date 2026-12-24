// SPDX-License-Identifier: MIT
//! This module converts a doc comment of Java into its text: the lines without their margin, joined with line feeds.
//! Each byte of the text retains its source place, and the line feed between two lines has none.

use std::ops::Range;

use crate::parse::extract::{Comment, CommentLineOffset, comment_line_range};
use crate::parse::markdown::Source;

/// Returns the text of `comment`.
/// A comment that opens with `///` is a Markdown comment, and any other is a traditional one.
pub(super) fn source_of(comment: &Comment) -> Source {
    let ranges = if comment.form.is_line() { markdown_ranges(comment) } else { traditional_ranges(comment) };
    let mut source = Source::default();
    for (index, (line, range)) in comment.lines.iter().zip(ranges).enumerate() {
        if index > 0 {
            source.text.push('\n');
            source.places.push(None);
        }
        source.places.extend(line.places_in(&range));
        source.text.push_str(line.text_in(&range));
    }
    source
}

/// Returns the text of each line of a traditional comment, as byte ranges of the line.
/// The first line loses `/` and its run of stars, and each other line loses its blanks and its first run of stars.
/// <!-- tersely-off[terms]: "Leading Asterisks" is the title of a section of the spec. -->
/// A line without a star retains its blanks, and the blanks after the stars stay, as the section "Leading Asterisks" of
/// the spec says.
/// <!-- tersely-on -->
/// The last line loses `*/` and the run of stars before it.
/// The spec names no such run, and javadoc 25.0.5.1 drops it.
fn traditional_ranges(comment: &Comment) -> Vec<Range<CommentLineOffset>> {
    let last_index = comment.lines.len().saturating_sub(1);
    comment
        .lines
        .iter()
        .enumerate()
        .map(|(index, line)| {
            let bytes = line.text_with_syntax.as_bytes();
            let mut end = bytes.len();
            if index == last_index && line.text_with_syntax.ends_with("*/") {
                end -= 1;
                while end > 0 && bytes[end - 1] == b'*' {
                    end -= 1;
                }
            }
            let mut start = usize::from(index == 0);
            if index > 0 {
                while start < end && matches!(bytes[start], b' ' | b'\t' | b'\x0c') {
                    start += 1;
                }
            }
            // The stars of the comment closer count as the margin of the last line, as in ` */`.
            if bytes.get(start) == Some(&b'*') {
                while bytes.get(start) == Some(&b'*') {
                    start += 1;
                }
            } else if index > 0 {
                start = 0;
            }
            comment_line_range(start.min(end)..end)
        })
        .collect()
}

/// Returns the text of each line of a Markdown comment, as byte ranges of the line.
/// Each line loses `///`, and then the indent that all lines with a character other than blanks share.
/// A line of blanks decides nothing for that indent, and it contains no text.
/// The section "Markdown Content" of the spec defines these steps, and it retains the trailing blanks, which can end a
/// line.
fn markdown_ranges(comment: &Comment) -> Vec<Range<CommentLineOffset>> {
    let line_bodies: Vec<&str> =
        comment.lines.iter().map(|line| line.text_with_syntax.get(3..).unwrap_or_default()).collect();
    // CommonMark treats a line of blanks as blank, so a line of another space, such as U+2003, contains text.
    let is_blank_line = |text: &str| text.chars().all(|ch| matches!(ch, ' ' | '\t' | '\x0c'));
    let shared_indent = line_bodies
        .iter()
        .filter(|text| !is_blank_line(text))
        .map(|text| text.len() - text.trim_start_matches([' ', '\t', '\x0c']).len())
        .min()
        .unwrap_or(0);
    comment
        .lines
        .iter()
        .zip(&line_bodies)
        .map(|(line, text)| {
            let end = line.text_with_syntax.len();
            let start = if is_blank_line(text) { end } else { (3 + shared_indent).min(end) };
            comment_line_range(start..end)
        })
        .collect()
}
