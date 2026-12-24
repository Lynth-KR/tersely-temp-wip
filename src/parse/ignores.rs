// SPDX-License-Identifier: MIT
//! This module applies `block-ignores` and `token-ignores` to the comments of a file before any reader reads them.
//!
//! A pattern matches the text of a comment without its delimiters, such as `#` or `//`.
//! Each match of `block-ignores` becomes blanks of the same byte length in the text of the comment line.
//! Each match of `token-ignores` becomes a word of that length.
//! After the reader reads the word, the parse layer masks it as code.
//! If only blanks follow a match of `token-ignores` on its line, that match becomes spaces instead.
//! So each byte retains its source place, and no rule reads the text of a match as prose.
//! The source of the file stays as it is, so a fix writes the text of each match back unchanged.

use std::ops::Range;

use fancy_regex::Regex as FancyRegex;
use regex::Regex;

use crate::text::position::{ByteInLine, LineNumber, raw_byte_range};

use super::extract::{Comment, CommentLineOffset};
use super::ir::blocks::{BlankedRanges, MaskedRanges};

/// This compiled pattern is a `regex::Regex` when possible and a `fancy_regex::Regex` for lookaround.
#[derive(Clone, Debug)]
pub(crate) enum Pattern {
    Plain(Regex),
    Fancy(FancyRegex),
}

impl Pattern {
    fn compile(pattern: &str) -> Option<Self> {
        Regex::new(pattern).ok().map(Self::Plain).or_else(|| FancyRegex::new(pattern).ok().map(Self::Fancy))
    }

    /// Appends the byte range of each match in `text` to `ranges`.
    fn find_ranges(&self, text: &str, ranges: &mut Vec<Range<usize>>) {
        match self {
            Self::Plain(regex) => ranges.extend(regex.find_iter(text).map(|it| it.range())),
            Self::Fancy(regex) => ranges.extend(regex.find_iter(text).flatten().map(|it| it.range())),
        }
    }
}

/// Returns the compiled patterns in the order of `patterns`, without the invalid ones.
/// The configuration reports an invalid pattern when it loads.
pub(crate) fn compile(patterns: &[String]) -> Vec<Pattern> {
    patterns.iter().filter_map(|pattern| Pattern::compile(pattern)).collect()
}

pub(crate) struct MaskedDocument {
    /// This text retains the byte length of the source, with block matches blanked and token matches masked or blanked.
    pub(crate) text: String,
    /// These byte ranges in `text` became spaces.
    pub(crate) blanked_ranges: Vec<Range<usize>>,
    pub(crate) masked_ranges_by_line: MaskedRanges,
}

/// These ranges are the parts of the comments that the ignore patterns replaced.
pub(crate) struct IgnoredRanges {
    pub(crate) blanked_ranges_by_line: BlankedRanges,
    pub(crate) masked_ranges_by_line: MaskedRanges,
}

impl MaskedDocument {
    /// Returns the blanked text of each line of `source`, the document before the patterns ran on it.
    pub(crate) fn blanked_ranges_by_line(&self, source: &str) -> BlankedRanges {
        if self.blanked_ranges.is_empty() {
            return BlankedRanges::new();
        }
        source
            .split('\n')
            .zip(self.text.split('\n'))
            .enumerate()
            .map(|(line_index, (line, masked_line))| {
                (LineNumber::of_index(line_index), blanked_ranges_of(line, masked_line, ByteInLine::ZERO))
            })
            .filter(|(_, ranges)| !ranges.is_empty())
            .collect()
    }
}

/// Returns where `masked_text` has blanks in place of the text of `text`, which starts at `start` in its line.
/// Each range starts at the first byte that became a blank, and includes the blanks after it.
fn blanked_ranges_of(text: &str, masked_text: &str, start: ByteInLine) -> Vec<Range<ByteInLine>> {
    let mut ranges = Vec::new();
    let mut blanked_start = None;
    for (offset, (byte, masked_byte)) in text.bytes().zip(masked_text.bytes()).enumerate() {
        // `BlockLead::include_blanked_text` compares the end of a range with the start of the content.
        // So a range includes the blanks before the content.
        if !matches!(masked_byte, b' ' | b'\t') {
            ranges.extend(blanked_start.take().map(|blanked_start| blanked_start..start + offset));
        } else if byte != masked_byte && blanked_start.is_none() {
            blanked_start = Some(start + offset);
        }
    }
    ranges.extend(blanked_start.map(|blanked_start| blanked_start..start + text.len()));
    ranges
}

/// Returns the bytes of `text` with each character that starts inside one of `match_ranges` replaced by spaces.
/// A line feed stays.
/// The replacement preserves the byte length of the text, so an offset in the result is an offset in `text`.
fn blank_bytes(text: &str, match_ranges: &[Range<usize>]) -> Vec<u8> {
    let mut bytes = text.as_bytes().to_vec();
    for range in match_ranges {
        let start = text.ceil_char_boundary(range.start.min(text.len()));
        let end = text.ceil_char_boundary(range.end.min(text.len()));
        if start >= end {
            continue;
        }
        for (offset, ch) in text[start..end].char_indices() {
            if ch != '\n' {
                bytes[start + offset..start + offset + ch.len_utf8()].fill(b' ');
            }
        }
    }
    bytes
}

/// Returns the text of `bytes`, which contains ASCII in place of whole characters of `text`.
fn text_of_bytes(bytes: Vec<u8>, text: &str) -> String {
    String::from_utf8(bytes).unwrap_or_else(|_| text.to_string())
}

/// Each byte of a masked token becomes this letter, because a grammar reads letters as plain text unless a markup
/// character precedes them.
/// Docutils reads `xx.` at the start of a line as a list item, so the letter is not a Roman numeral.
const MASK_LETTER: u8 = b'z';

/// This struct is a line after the token patterns ran on it.
struct MaskedLine {
    text: String,
    /// The bytes in these ranges became spaces.
    blanked_ranges: Vec<Range<usize>>,
    /// The bytes in these ranges became `MASK_LETTER`.
    masked_ranges: Vec<Range<usize>>,
}

/// Masks each match of a token pattern, given as a byte range in the line `text`, with a word of the same byte length.
/// A match that only blanks follow becomes spaces instead.
fn mask_tokens(text: &str, match_ranges: &[Range<usize>]) -> MaskedLine {
    let mut bytes = blank_bytes(text, match_ranges);
    let mut blanked_ranges = Vec::new();
    let mut masked_ranges = Vec::new();
    for range in match_ranges {
        let range = text.ceil_char_boundary(range.start)..text.ceil_char_boundary(range.end);
        // A match can fill a line, such as a copyright line.
        // If a word replaces that match, the line joins the sentence of the next line.
        // Then `ambiguous-sentence-boundary` reports the line.
        if range.is_empty() || text[range.end..].trim().is_empty() {
            blanked_ranges.push(range);
        } else {
            bytes[range.clone()].fill(MASK_LETTER);
            masked_ranges.push(range);
        }
    }
    MaskedLine { text: text_of_bytes(bytes, text), blanked_ranges, masked_ranges }
}

/// Returns a document with each match of `block_patterns` blanked and each match of `token_patterns` masked.
/// A block pattern runs on the whole text, and a token pattern matches within one line.
/// The result preserves the byte length of `text` and its line feeds.
/// A document has no delimiters, so a pattern matches the text of the file as it is.
pub(crate) fn apply_to_document(text: &str, block_patterns: &[Pattern], token_patterns: &[Pattern]) -> MaskedDocument {
    let mut block_ranges = Vec::new();
    for pattern in block_patterns {
        pattern.find_ranges(text, &mut block_ranges);
    }
    let blanked_text = text_of_bytes(blank_bytes(text, &block_ranges), text);
    let mut blanked_ranges = block_ranges;
    let mut masked_ranges_by_line = MaskedRanges::new();
    if token_patterns.is_empty() {
        return MaskedDocument { text: blanked_text, blanked_ranges, masked_ranges_by_line };
    }
    let mut masked_text = String::with_capacity(blanked_text.len());
    for (line_index, line) in blanked_text.split('\n').enumerate() {
        if line_index > 0 {
            masked_text.push('\n');
        }
        let line_start = masked_text.len();
        let mut match_ranges = Vec::new();
        for pattern in token_patterns {
            pattern.find_ranges(line, &mut match_ranges);
        }
        let masked_line = mask_tokens(line, &match_ranges);
        masked_text.push_str(&masked_line.text);
        blanked_ranges.extend(
            masked_line.blanked_ranges.into_iter().map(|range| line_start + range.start..line_start + range.end),
        );
        add_masked_ranges(
            &mut masked_ranges_by_line,
            LineNumber::of_index(line_index),
            ByteInLine::ZERO,
            &masked_line.masked_ranges,
        );
    }
    MaskedDocument { text: masked_text, blanked_ranges, masked_ranges_by_line }
}

/// Adds `text_ranges`, byte ranges in a text that starts at `text_start` in the line `line_number`, to `masked_ranges`.
fn add_masked_ranges(
    masked_ranges: &mut MaskedRanges,
    line_number: LineNumber,
    text_start: ByteInLine,
    text_ranges: &[Range<usize>],
) {
    if !text_ranges.is_empty() {
        let line_ranges = text_ranges.iter().map(|range| text_start + range.start..text_start + range.end);
        masked_ranges.entry(line_number).or_default().extend(line_ranges);
    }
}

struct CommentLineLocation {
    comment_index: usize,
    line_index: usize,
    line_number: LineNumber,
    uncommented_range: Range<CommentLineOffset>,
    follows_code: bool,
}

fn uncommented_text_of<'a>(comments: &'a [Comment], comment_line: &CommentLineLocation) -> &'a str {
    comments[comment_line.comment_index].lines[comment_line.line_index].text_in(&comment_line.uncommented_range)
}

/// Replaces the uncommented text of `comment_line` in `comments` with `replacement`, which has the same byte length.
/// It adds the text that becomes blanks to `blanked_ranges`.
fn write_comment_line(
    comments: &mut [Comment],
    comment_line: &CommentLineLocation,
    replacement: &str,
    blanked_ranges: &mut BlankedRanges,
) {
    let line = &mut comments[comment_line.comment_index].lines[comment_line.line_index];
    let uncommented_start = line.source_offset_of(comment_line.uncommented_range.start);
    let range = raw_byte_range(&comment_line.uncommented_range);
    if let Some(existing) = line.text_with_syntax.get(range.clone())
        && existing.len() == replacement.len()
        && existing != replacement
    {
        blanked_ranges.entry(line.number).or_default().extend(blanked_ranges_of(
            existing,
            replacement,
            uncommented_start,
        ));
        // The token patterns run after the block patterns, so `text_with_syntax` can already contain a mask here.
        // Only the first write of a line reads the text of the source.
        line.unmasked_text.get_or_insert_with(|| line.text_with_syntax.clone());
        line.text_with_syntax.replace_range(range, replacement);
    }
}

/// Blanks each match of `block_patterns` in each comment block of `comments`.
/// It also masks each match of `token_patterns` in each line.
/// A comment block is the comment lines that follow each other, joined with line feeds, in source order.
/// A comment after code on its line is a block of its own.
pub(crate) fn apply_to_comments(
    comments: &mut [Comment],
    block_patterns: &[Pattern],
    token_patterns: &[Pattern],
) -> IgnoredRanges {
    let mut ignored_ranges =
        IgnoredRanges { blanked_ranges_by_line: BlankedRanges::new(), masked_ranges_by_line: MaskedRanges::new() };
    if block_patterns.is_empty() && token_patterns.is_empty() {
        return ignored_ranges;
    }
    let mut comment_lines = Vec::new();
    for (comment_index, comment) in comments.iter().enumerate() {
        for (line_index, line) in comment.lines.iter().enumerate() {
            comment_lines.push(CommentLineLocation {
                comment_index,
                line_index,
                line_number: line.number,
                uncommented_range: line.uncommented.clone(),
                follows_code: comment.follows_code && line_index == 0,
            });
        }
    }
    comment_lines.sort_by_key(|comment_line| comment_line.line_number);
    if !block_patterns.is_empty() {
        let mut group_start = 0;
        while group_start < comment_lines.len() {
            let mut group_end = group_start + 1;
            while group_end < comment_lines.len()
                && comment_lines[group_end].line_number <= comment_lines[group_end - 1].line_number.next()
                && !comment_lines[group_end].follows_code
                && !comment_lines[group_end - 1].follows_code
            {
                group_end += 1;
            }
            let group = &comment_lines[group_start..group_end];
            let block_text = group
                .iter()
                .map(|comment_line| uncommented_text_of(comments, comment_line))
                .collect::<Vec<_>>()
                .join("\n");
            let mut match_ranges = Vec::new();
            for pattern in block_patterns {
                pattern.find_ranges(&block_text, &mut match_ranges);
            }
            if !match_ranges.is_empty() {
                let blanked_block = text_of_bytes(blank_bytes(&block_text, &match_ranges), &block_text);
                let mut offset = 0;
                for comment_line in group {
                    let line_len = comment_line.uncommented_range.end - comment_line.uncommented_range.start;
                    let line_range = offset..offset + line_len;
                    let blanked_line = &blanked_block[line_range.clone()];
                    comments[comment_line.comment_index].lines[comment_line.line_index].starts_with_ignored_block =
                        blanked_line.starts_with(' ') && !block_text[line_range].starts_with(' ');
                    write_comment_line(
                        comments,
                        comment_line,
                        blanked_line,
                        &mut ignored_ranges.blanked_ranges_by_line,
                    );
                    offset += line_len + 1;
                }
            }
            group_start = group_end;
        }
    }
    if !token_patterns.is_empty() {
        for comment_line in &comment_lines {
            let line_text = uncommented_text_of(comments, comment_line);
            let mut match_ranges = Vec::new();
            for pattern in token_patterns {
                pattern.find_ranges(line_text, &mut match_ranges);
            }
            if !match_ranges.is_empty() {
                let masked_line = mask_tokens(line_text, &match_ranges);
                let line = &comments[comment_line.comment_index].lines[comment_line.line_index];
                let text_start = line.source_offset_of(comment_line.uncommented_range.start);
                add_masked_ranges(
                    &mut ignored_ranges.masked_ranges_by_line,
                    line.number,
                    text_start,
                    &masked_line.masked_ranges,
                );
                write_comment_line(
                    comments,
                    comment_line,
                    &masked_line.text,
                    &mut ignored_ranges.blanked_ranges_by_line,
                );
            }
        }
    }
    ignored_ranges
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::comments_of;
    use crate::text::position::CharColumn;

    fn compile_patterns(raw_patterns: &[&str]) -> Vec<Pattern> {
        compile(&raw_patterns.iter().map(ToString::to_string).collect::<Vec<_>>())
    }

    fn comment_lines(comments: &[Comment]) -> Vec<&str> {
        comments.iter().flat_map(|comment| comment.lines.iter().map(|line| line.text_with_syntax.as_str())).collect()
    }

    #[test]
    fn mask_tokens_writes_a_word_before_trailing_text_and_blanks_at_the_end_of_a_line() {
        let masked_text = |text, match_range| mask_tokens(text, &[match_range]).text;
        assert_eq!(masked_text("Keep it, skip this, keep it.", 9..18), "Keep it, zzzzzzzzz, keep it.");
        assert_eq!(masked_text("Keep it, end", 9..12), "Keep it,    ");
        assert_eq!(masked_text("ab rest", 0..2), "zz rest");
        assert_eq!(masked_text("\u{e9} \u{20ac}\u{20ac}\u{20ac} end", 3..12), "\u{e9} zzzzzzzzz end");
        assert_eq!(text_of_bytes(blank_bytes("\u{e9}\u{20ac}\ne", std::slice::from_ref(&(0..5))), ""), "     \ne");
    }

    #[test]
    fn a_pattern_matches_the_uncommented_text_as_the_example_of_the_configuration_does() {
        // `docs/configuration/prose.md` shows this pattern for the `/* globals */` comments of JSHint.
        let mut comments = comments_of("a.js", "/* globals a, b */\nlet x = a;\n").unwrap_or_default();
        apply_to_comments(&mut comments, &compile_patterns(&[r"\A[ \t]*globals\b[^\n]*"]), &[]);
        assert_eq!(comment_lines(&comments), ["/*              */"]);
    }

    #[test]
    fn a_block_pattern_spans_the_lines_of_a_block_and_a_token_pattern_masks_within_a_line() {
        let text = "// One; caf\u{e9}.\n// Two; skip.\n// @contract max_digits: Value stays.\nfn f() {}\n";
        let mut comments = comments_of("a.rs", text).unwrap_or_default();
        apply_to_comments(
            &mut comments,
            &compile_patterns(&[r"(?s)caf\u{e9}.*skip\."]),
            &compile_patterns(&[r"(?<=@contract )\S+:?"]),
        );
        // A blanked character retains its byte width, so a byte offset in the text is an offset in the line.
        assert_eq!(
            comment_lines(&comments),
            ["// One;       ", "//           ", "// @contract zzzzzzzzzzz Value stays."]
        );
    }

    #[test]
    fn a_column_after_masked_text_counts_the_characters_of_the_source() {
        let block_patterns = compile_patterns(&["caf\u{e9} "]);
        let token_patterns = compile_patterns(&["\u{20ac}+"]);
        let no_patterns: &[Pattern] = &[];
        let text = "// caf\u{e9} \u{20ac}\u{20ac}\u{20ac} last.\n";
        let last_word_start = ByteInLine::new(text.find("last").unwrap_or_default());
        for (block_patterns, token_patterns) in [
            (no_patterns, no_patterns),
            (&block_patterns, no_patterns),
            (no_patterns, &token_patterns),
            (&block_patterns, &token_patterns),
        ] {
            let mut comments = comments_of("a.rs", text).unwrap_or_default();
            apply_to_comments(&mut comments, block_patterns, token_patterns);
            assert_eq!(comments[0].lines[0].column_of(last_word_start), CharColumn::new(13));
        }
    }

    #[test]
    fn apply_to_document_applies_a_block_pattern_over_the_whole_text_and_a_token_pattern_in_each_line() {
        let text = "One; caf\u{e9}.\nTwo; skip.\nKeep skip here.\n";
        let masked_document =
            apply_to_document(text, &compile_patterns(&[r"(?s)caf\u{e9}.*Two"]), &compile_patterns(&["skip"]));
        assert_eq!(masked_document.text, "One;       \n   ; zzzz.\nKeep zzzz here.\n");
        assert_eq!(masked_document.text.len(), text.len());
        // A masked token is not a blanked range.
        assert_eq!(masked_document.blanked_ranges.len(), 1);
        assert_eq!(masked_document.blanked_ranges[0], 5..15);
    }

    #[test]
    fn a_comment_after_code_is_a_block_of_its_own_and_the_delimiters_stay() {
        let text = "x = \"skip\"  # caf\u{e9} skip\n# here.\n";
        let mut comments = comments_of("a.py", text).unwrap_or_default();
        apply_to_comments(&mut comments, &compile_patterns(&[r"(?s)skip.*here"]), &[]);
        assert_eq!(comment_lines(&comments), ["# caf\u{e9} skip", "# here."]);
        apply_to_comments(&mut comments, &[], &compile_patterns(&["skip"]));
        assert_eq!(comment_lines(&comments), ["# caf\u{e9}     ", "# here."]);
    }

    #[test]
    fn a_pattern_reads_a_block_comment_without_its_stars() {
        let text = "/*\n * Permission is granted.\n * THE SOFTWARE.\n */\nint x;\n";
        let mut comments = comments_of("a.c", text).unwrap_or_default();
        apply_to_comments(&mut comments, &compile_patterns(&[r"(?s)Permission.*SOFTWARE\."]), &[]);
        assert_eq!(comment_lines(&comments), ["/*", " *                       ", " *              ", " */"]);
    }
}
