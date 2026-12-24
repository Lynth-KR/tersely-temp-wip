// SPDX-License-Identifier: MIT AND (MIT OR Apache-2.0)
//! This module is the reader of the rustdoc comments of Rust.
//!
//! It passes the text that rustdoc produces to `pulldown-cmark` 0.11.3, the version that rustdoc 1.99.1 uses.
//! The lexer retains the text after the comment marker as written.
//! `beautify_doc_string` removes the stars of a block comment.
//! `unindent_doc_fragments` removes the indent that the lines of the doc comment share.
//! rustdoc reads all the doc comments of an item as one text, whatever is between them.
//! The reader reads each run of doc comments that nothing splits as a block of its own.
//! `split-doc-comment` reports the place where a plain comment, a blank line or an attribute splits two runs.
//! Each byte of the text retains its place in the source, so the steps add no space and move none.
//!
//! The text below, from `rustdoc/README.md`, states the places of prose that the reader extracts and how it reads them.
#![doc = include_str!("rustdoc/README.md")]

use std::ops::Range;

use crate::parse::extract::{Comment, CommentLineOffset, DocValuePosition, Line, comment_line_range};
use crate::parse::ir::blocks::{Block, Kind, ReaderOutput};
use crate::parse::ir::map::ends_with_line_stop;
use crate::parse::markdown::Source;
use crate::parse::nesting::{self, NestingOverflow};
use markdown::MarkdownOutput;

mod levels;
mod links;
mod markdown;

/// Returns the blocks of the doc comment `comment` of Rust.
/// `comment` opens with `///`, `//!`, `/**` or `/*!`.
/// Code can precede `comment` on the same line, as the lexer reads it.
/// A comment that nests more than 100 levels of lists or block quotes produces no block and a finding.
/// A comment after the value of a `doc` attribute in its list of attributes produces no block and no finding.
/// If a value follows the comment, `drop_unfinished_blocks` drops the block that the value can continue if no stop ends
/// that block.
pub(crate) fn read(comment: &Comment) -> ReaderOutput {
    // rustdoc treats the value of a `doc` attribute as a fragment of the text (`attrs_to_doc_fragments`).
    // The value can be a macro such as `include_str!`, whose text only the expansion produces.
    // A value can open a fence and not close it, so the comments after it can be code.
    // CommonMark never opens a closed block again, so the reader reads the comments before the first value.
    // A value can still define a footnote or a link that a closed block refers to, which the reader does not see.
    if comment.doc_value_position == DocValuePosition::Earlier {
        return ReaderOutput::default();
    }
    let opener_len = comment.syntax_opener().len();
    let mut text_line_indices = 0..comment.lines.len();
    let mut line_ranges: Vec<Range<CommentLineOffset>> = if comment.form.is_c_block() {
        let mut line_ranges = block_ranges(&comment.lines, opener_len);
        text_line_indices = beautify(&comment.lines, &mut line_ranges);
        line_ranges
    } else {
        comment.lines.iter().map(|line| line_range(&line.text_with_syntax, opener_len)).collect()
    };
    let text_lines = &comment.lines[text_line_indices.clone()];
    let text_ranges = &mut line_ranges[text_line_indices];
    unindent(text_lines, text_ranges);
    let mut source = Source::default();
    for (index, (line, range)) in text_lines.iter().zip(text_ranges.iter()).enumerate() {
        if index > 0 {
            source.text.push('\n');
            source.places.push(None);
        }
        source.places.extend(line.places_in(range));
        source.text.push_str(line.text_in(range));
    }
    if let Some(offset) = levels::overflow_offset(&source.text) {
        let overflow = NestingOverflow { place: source.place_near(offset) };
        return nesting::comment_output(&comment.lines, overflow, "block quotes or lists");
    }
    // The rustdoc book says nothing about the character references of HTML.
    // `pulldown-cmark` 0.11.3 decodes none in an HTML block.
    // So the reader retains each as written (`decodes_nothing`), as the shared rules of the readers say.
    // The same parser links no bare URL, and rustdoc 1.99.1 only warns about one (`rustdoc::bare_urls`).
    // So the reader sets no `links_bare_urls`, and the unit step masks each bare URL.
    let MarkdownOutput { mut output, open_ended_block_index } = markdown::blocks(&source);
    if comment.doc_value_position == DocValuePosition::Next
        && let Some(index) = open_ended_block_index
    {
        drop_unfinished_blocks(&mut output.blocks[index..]);
    }
    output
}

/// Drops the text of `open_ended_blocks` if no stop ends the first of them.
/// The value of a `doc` attribute can continue the first block, and the others are the alt text of its images.
/// If the block ends with the stop of a sentence, its sentences are complete, so the rules read them.
/// Otherwise its last sentence can end in the value, or its last line can be the header of a table.
/// Then the text of the blocks becomes `Kind::Dropped`.
fn drop_unfinished_blocks(open_ended_blocks: &mut [Block]) {
    let ends_with_stop = open_ended_blocks.first().is_some_and(|block| {
        // A stop inside code, such as the one of `a.`, ends no sentence.
        let visible_runs = block.runs.iter().filter(|run| matches!(run.kind, Kind::Prose | Kind::Masked));
        let visible_text: String =
            visible_runs.map(|run| if run.kind == Kind::Masked { "code" } else { &run.text }).collect();
        // A sentence can continue after a colon, so a colon at the end does not count as a stop here.
        ends_with_line_stop(&visible_text)
    });
    if ends_with_stop {
        return;
    }
    for block in open_ended_blocks {
        for run in block.runs.iter_mut().filter(|run| !run.kind.is_break()) {
            run.kind = Kind::Dropped;
        }
    }
}

/// Returns the byte range of a line of `///` or `//!` after its comment marker.
/// The range contains the space after the comment marker.
/// The lexer reads the content from the byte after the comment marker, as `rustc_parse::lexer` does.
fn line_range(text: &str, marker_len: usize) -> Range<CommentLineOffset> {
    let leading_blank_len = text.len() - text.trim_start().len();
    comment_line_range((leading_blank_len + marker_len).min(text.len())..text.len())
}

/// Returns the content byte range of each line of a block comment between its comment opener and its comment closer.
/// `rustc_lexer` nests `/* */`.
/// `block_comment` of rustdoc 1.99.1 reads the rest of the source into a comment that nothing closes.
/// Its `terminated` is false, and `rustc_parse::lexer` reports an error and retains that text with no `*/` to drop.
/// The reader follows the lexer, so the text up to the end of the file is the comment.
/// The extraction provides it that way.
fn block_ranges(lines: &[Line], opener_len: usize) -> Vec<Range<CommentLineOffset>> {
    let mut ranges = Vec::with_capacity(lines.len());
    let mut depth = 1usize;
    for (index, line) in lines.iter().enumerate() {
        let text = &line.text_with_syntax;
        let begin = if index == 0 { opener_len } else { 0 };
        let bytes = text.as_bytes();
        let mut at = begin;
        let mut end = text.len();
        while at < bytes.len() {
            match bytes.get(at..at + 2) {
                Some(b"/*") => {
                    depth += 1;
                    at += 2;
                }
                Some(b"*/") => {
                    depth -= 1;
                    if depth == 0 {
                        end = at;
                        break;
                    }
                    at += 2;
                }
                _ => at += 1,
            }
        }
        ranges.push(comment_line_range(begin.min(end)..end));
    }
    ranges
}

/// Removes from `ranges` what `beautify_doc_string` removes from the content of a block comment.
/// The returned range contains the indices of the lines that remain.
/// The range of a removed line has no meaning.
/// A removed line is not a blank line, because a blank line ends a paragraph.
/// The content of a block comment on one line stays as it is.
fn beautify(lines: &[Line], ranges: &mut [Range<CommentLineOffset>]) -> Range<usize> {
    if ranges.len() < 2 {
        return 0..ranges.len();
    }
    let text = |index: usize, range: &Range<CommentLineOffset>| lines[index].text_in(range);
    // `str::lines` produces no empty line after the last line feed, so an empty last line is not a line.
    let mut end_index = ranges.len();
    if ranges.last().is_some_and(Range::is_empty) {
        end_index -= 1;
    }
    // `get_vertical_trim` drops a first line of stars, and an empty first line counts as one.
    // It drops a last line of stars too.
    let mut start_index = 0;
    if text(0, &ranges[0]).chars().all(|c| c == '*') {
        start_index = 1;
    }
    if end_index > start_index
        && !text(end_index - 1, &ranges[end_index - 1]).is_empty()
        && text(end_index - 1, &ranges[end_index - 1]).chars().all(|c| c == '*')
    {
        end_index -= 1;
    }
    let prefix = horizontal_trim(lines, ranges, start_index..end_index);
    let Some(prefix) = prefix else {
        return start_index..end_index;
    };
    for (line, range) in lines[start_index..end_index].iter().zip(&mut ranges[start_index..end_index]) {
        let line = line.text_in(range);
        if let Some(rest) = line.strip_prefix(prefix.as_str()) {
            range.start += prefix.len();
            // `beautify_doc_string` strips `*` only for `*`, `* `, or `**`, so Markdown `*emphasis*` stays intact.
            if rest == "*" || rest.starts_with("* ") || rest.starts_with("**") {
                range.start += 1;
            }
        }
    }
    start_index..end_index
}

/// Returns the prefix that `get_horizontal_trim` of `beautify_doc_string` finds for `line_window`, or `None`.
fn horizontal_trim(lines: &[Line], ranges: &[Range<CommentLineOffset>], line_window: Range<usize>) -> Option<String> {
    let line_texts: Vec<&str> = line_window.map(|index| lines[index].text_in(&ranges[index])).collect();
    // `get_horizontal_trim` skips a first block-comment line without `*`, so the later starred lines are still trimmed.
    let mut first_index = usize::from(line_texts.first().is_some_and(|line| !line.trim_start().starts_with('*')));
    let mut end_index = line_texts.len();
    while first_index < end_index && line_texts[first_index].trim().is_empty() {
        first_index += 1;
    }
    while end_index > first_index && line_texts[end_index - 1].trim().is_empty() {
        end_index -= 1;
    }
    let mut star_column = usize::MAX;
    let mut has_seen_star = false;
    for line in &line_texts[first_index..end_index] {
        for (at, ch) in line.chars().enumerate() {
            if at > star_column || !"* \t".contains(ch) {
                return None;
            }
            if ch == '*' {
                if has_seen_star {
                    if star_column != at {
                        return None;
                    }
                } else {
                    star_column = at;
                    has_seen_star = true;
                }
                break;
            }
        }
        if star_column >= line.len() {
            return None;
        }
    }
    Some(line_texts[first_index..end_index].first()?[..star_column].to_string())
}

/// Removes the indent that all lines share, as `unindent_doc_fragments` does.
/// It is the least number of blanks that a line with a character other than blanks starts with.
/// A line of blanks does not affect the indent, and it contains no text afterward.
fn unindent(lines: &[Line], ranges: &mut [Range<CommentLineOffset>]) {
    let is_blank = |text: &str| text.trim().is_empty();
    let common_indent = lines
        .iter()
        .zip(ranges.iter())
        .map(|(line, range)| line.text_in(range))
        .filter(|text| !is_blank(text))
        .map(|text| text.len() - text.trim_start_matches([' ', '\t']).len())
        .min()
        .unwrap_or(0);
    for (line, range) in lines.iter().zip(ranges.iter_mut()) {
        if is_blank(line.text_in(range)) {
            range.start = range.end;
        } else {
            range.start += common_indent;
        }
    }
}

#[cfg(test)]
mod tests;
