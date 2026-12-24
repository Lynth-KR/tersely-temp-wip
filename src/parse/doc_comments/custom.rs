// SPDX-License-Identifier: MIT
//! This module is the reader of custom doc comments configured under `[doc-formats]`.
//!
//! The extraction removes the comment syntax from each comment.
//! Then this reader removes the shared leading spaces.
//! It parses each comment as GitHub Flavored Markdown.
//! Every byte retains its source place.
//!
//! The text below, from `custom/README.md`, states the places of prose that this reader accepts and how it reads them.
#![doc = include_str!("custom/README.md")]

use std::ops::Range;

use crate::parse::extract::{Comment, CommentForm, CommentLineOffset, Line};
use crate::parse::ir::blocks::ReaderOutput;
use crate::parse::markdown::{Source, gfm};
use crate::parse::nesting;

/// Returns the byte length of leading ASCII spaces in `text`.
/// Tabs remain in place so GitHub Flavored Markdown interprets tab-indented lines as indented code blocks.
fn leading_space_len(text: &str) -> usize {
    text.bytes().take_while(|&byte| byte == b' ').count()
}

/// Returns the count of leading spaces that each line of `lines` with text has in its range of `ranges`.
fn shared_indent_len(lines: &[Line], ranges: &[Range<CommentLineOffset>]) -> usize {
    lines
        .iter()
        .zip(ranges)
        .map(|(line, range)| line.text_in(range))
        .filter(|text| !text.trim().is_empty())
        .map(leading_space_len)
        .min()
        .unwrap_or(0)
}

/// Returns the byte range inside `text_with_syntax` for each line of `comment` after stripping comment syntax and
/// shared leading spaces.
fn dedented_ranges(comment: &Comment) -> Vec<Range<CommentLineOffset>> {
    let mut ranges: Vec<_> = comment.lines.iter().map(|line| line.uncommented.clone()).collect();
    if ranges.is_empty() {
        return ranges;
    }
    match comment.form {
        CommentForm::Line(_) => {
            let shared_indent = shared_indent_len(&comment.lines, &ranges);
            for (line, range) in comment.lines.iter().zip(&mut ranges) {
                let text = line.text_in(range);
                let cut = leading_space_len(text).min(shared_indent);
                range.start += cut;
            }
        }
        CommentForm::Block(_) | CommentForm::Docstring(_) => {
            if ranges.len() == 1 {
                let text = comment.lines[0].text_in(&ranges[0]);
                let leading_len = text.len() - text.trim_start().len();
                let start = ranges[0].start + leading_len;
                // In a comment of blanks alone, the end of the trimmed text is before `start`.
                // Without `max`, the range is inverted, and the slice of the line panics.
                let end = start.max(ranges[0].start + text.trim_end().len());
                ranges[0] = start..end;
                return ranges;
            }
            let first_text = comment.lines[0].text_in(&ranges[0]);
            if first_text.trim().is_empty() {
                ranges[0].start = ranges[0].end;
            } else {
                let leading_len = first_text.len() - first_text.trim_start().len();
                ranges[0].start += leading_len;
            }
            let shared_indent = shared_indent_len(&comment.lines[1..], &ranges[1..]);
            for (line, range) in comment.lines.iter().zip(&mut ranges).skip(1) {
                let text = line.text_in(range);
                if text.trim().is_empty() {
                    range.start = range.end;
                } else {
                    let cut = leading_space_len(text).min(shared_indent);
                    range.start += cut;
                }
            }
        }
    }
    ranges
}

/// Returns the blocks of the custom doc comment `comment`, parsed as GitHub Flavored Markdown.
pub(crate) fn read(comment: &Comment) -> ReaderOutput {
    let ranges = dedented_ranges(comment);
    let mut source = Source::default();
    for (index, (line, range)) in comment.lines.iter().zip(&ranges).enumerate() {
        if index > 0 {
            source.text.push('\n');
            source.places.push(None);
        }
        source.places.extend(line.places_in(range));
        source.text.push_str(line.text_in(range));
    }
    gfm::blocks(&source)
        .unwrap_or_else(|overflow| nesting::comment_output(&comment.lines, overflow, "block quotes or lists"))
}
