// SPDX-License-Identifier: MIT
//! This module is the reader of Markdown files.
//!
//! A file is not a comment, so the reader strips no delimiters from it.
//! The reader receives the text after the ignore patterns have run on it, and assigns each byte its place.
//! Then it strips the labels of the project, and reads the result as GFM with front matter.
//! A directive of Tersely originates from the `markup` of the blocks, because a document has no comment layer.
//!
//! The text below, from `document/prose.md`, states the parts of a file that are prose and what each becomes.
#![doc = include_str!("document/prose.md")]

use std::ops::Range;

use crate::text::position::{ByteInLine, LineNumber};

use super::ignores::MaskedDocument;
use super::ir::blocks::ReaderOutput;
use super::ir::map::places_on_line;
use super::line_opening::{TagKind, TagMatch, Tags};
use super::markdown::{Source, gfm};
use super::nesting::{self, NestingOverflow};

/// Returns the blocks of the Markdown file `masked_document`.
/// It strips each label of `tags` from the line that the label opens.
/// `file_lines` contains the lines of the file, which provide the column of a finding.
/// A file that nests more than 100 levels of lists or block quotes produces no block and a finding.
pub(crate) fn read(masked_document: &MaskedDocument, file_lines: &[&str], tags: &Tags) -> ReaderOutput {
    let source = source(masked_document, tags);
    gfm::blocks_with_front_matter(&source)
        .unwrap_or_else(|overflow| nesting::document_output(overflow, file_lines, "block quotes or lists"))
}

/// Returns the text of the Markdown file `masked_document` with the place of each byte, as a reader reads it.
/// The text contains neither the blanks of an ignore pattern at the start of a line nor the labels of `tags`.
/// Each byte that stays retains its place in the file.
pub(crate) fn source(masked_document: &MaskedDocument, tags: &Tags) -> Source {
    remove_labels(&remove_lead_blanks(&source_of(&masked_document.text), &masked_document.blanked_ranges), tags)
}

/// Returns whether Tersely reads the file at `path` as an article of a documentation catalog of DocC.
/// It is a `.md` file under a folder whose name ends in `.docc`, which DocC treats as the catalog of its documents.
/// The match of the extensions is case-sensitive, as in `FileKind::from_name`.
pub(crate) fn is_docc_article(path: &str) -> bool {
    let has_extension =
        |name: &str, extension: &str| std::path::Path::new(name).extension() == Some(extension.as_ref());
    path.rsplit_once('/').is_some_and(|(folders, name)| {
        has_extension(name, "md") && folders.split('/').any(|folder| has_extension(folder, "docc"))
    })
}

/// Returns the blocks of the commit message `text`, which Git has stripped of its comment lines.
/// A message is GFM with no front matter, so a `---` line at its start is a thematic break.
pub(crate) fn read_message(text: &str) -> Result<ReaderOutput, NestingOverflow> {
    gfm::blocks(&source_of(text))
}

/// Returns `text` with the place of each byte: the line, counted from 1, and the byte offset in the line.
/// The line feed that ends a line has the place of that line, as a position that a finding can point at.
fn source_of(text: &str) -> Source {
    let mut source = Source { text: text.to_string(), places: Vec::with_capacity(text.len()) };
    for (line_index, line) in text.split_inclusive('\n').enumerate() {
        let line_number = LineNumber::of_index(line_index);
        source.places.extend(places_on_line(line_number, line, ByteInLine::ZERO));
    }
    source
}

/// Returns `source` without the blanks that an ignore pattern created at the start of a line, along with the places of
/// the bytes that stay.
/// `blanked_ranges` contains the span of each match that became spaces.
/// Four spaces or more before text form an indent, which GFM reads as code after a blank line.
/// With the blanks retained, GFM reads the prose after a match at the head of a line as code.
/// The indent that the file itself has stays.
fn remove_lead_blanks(source: &Source, blanked_ranges: &[Range<usize>]) -> Source {
    let length = source.text.len();
    let mut is_blanked_byte = vec![false; length];
    for range in blanked_ranges {
        is_blanked_byte[range.start.min(length)..range.end.min(length)].fill(true);
    }
    let mut text_bytes = Vec::with_capacity(source.text.len());
    let mut places = Vec::with_capacity(source.text.len());
    let mut is_leading_whitespace = true;
    for (byte_index, &byte) in source.text.as_bytes().iter().enumerate() {
        // A match can contain a line feed, and without that line feed the lines around it become one line.
        let is_line_feed = byte == b'\n';
        is_leading_whitespace = is_line_feed || is_leading_whitespace && matches!(byte, b' ' | b'\t');
        if is_line_feed || !(is_leading_whitespace && is_blanked_byte[byte_index]) {
            text_bytes.push(byte);
            places.push(source.places[byte_index]);
        }
    }
    // This function removes only whole characters of spaces, so the bytes that stay are text.
    Source { text: String::from_utf8(text_bytes).unwrap_or_default(), places }
}

/// Returns `source` without the label of the project that opens each line, with the places of the bytes that stay.
/// A line tag consumes its whole line, so the line is blank and ends the paragraph before it.
/// A paragraph tag consumes only its label, so its text stays in the paragraph of its line.
/// This function removes the bytes before GFM reads the text.
/// Blanks in place of a label of four or more bytes form an indent.
/// GFM reads such a line after a blank line as code.
/// Only a label can open a line here: a tag with `@` or `\` is text in Markdown, which assigns it no meaning.
fn remove_labels(source: &Source, tags: &Tags) -> Source {
    let mut filtered =
        Source { text: String::with_capacity(source.text.len()), places: Vec::with_capacity(source.text.len()) };
    let mut line_start = 0;
    for line in source.text.split_inclusive('\n') {
        let line_end = line_start + line.len();
        // A line of a CRLF file ends with a carriage return, which must not hide a label that ends its line.
        let content = line.trim_end_matches(['\r', '\n']);
        let removed_range = match tags.label_of(content) {
            Some(TagMatch { kind: TagKind::Line, .. }) => line_start..line_start + content.len(),
            Some(TagMatch { kind: TagKind::Paragraph, rest }) => {
                let indent = content.len() - content.trim_start().len();
                line_start + indent..line_start + content.len() - rest.len()
            }
            None => line_start..line_start,
        };
        for retained_range in [line_start..removed_range.start, removed_range.end..line_end] {
            filtered.text.push_str(&source.text[retained_range.clone()]);
            filtered.places.extend_from_slice(&source.places[retained_range]);
        }
        line_start = line_end;
    }
    filtered
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::ignores::{Pattern, apply_to_document, compile};
    use crate::parse::ir::blocks::{Kind, Skip};
    use crate::parse::ir::map::{Place, Scope};

    fn compile_patterns(patterns: &[&str]) -> Vec<Pattern> {
        compile(&patterns.iter().map(ToString::to_string).collect::<Vec<_>>())
    }

    fn block_summaries(output: &ReaderOutput) -> Vec<(Scope, String)> {
        output
            .blocks
            .iter()
            .map(|block| {
                let mut text = String::new();
                for run in &block.runs {
                    match run.kind {
                        Kind::Prose => text.push_str(&run.text),
                        Kind::Masked => {
                            text.push('`');
                            text.push_str(&run.text);
                            text.push('`');
                        }
                        Kind::Dropped => {}
                        Kind::Break(_) => text.push('|'),
                    }
                }
                (block.scope, text)
            })
            .collect()
    }

    #[test]
    fn each_byte_has_the_line_and_the_offset_of_the_file() {
        let output = read(&apply_to_document("# T\n\ncaf\u{e9} is *good*.\n", &[], &[]), &[], &Tags::default());
        let paragraph = &output.blocks[1];
        let places: Vec<_> = paragraph.runs.iter().flat_map(|run| run.places.iter().copied()).collect();
        assert_eq!(places[0], Some(Place::on(3, 0)));
        // The two bytes of the accented character share its offset, and the next byte follows them.
        assert_eq!(places[3], Some(Place::on(3, 3)));
        assert_eq!(places[4], Some(Place::on(3, 3)));
        assert_eq!(places[5], Some(Place::on(3, 5)));
        let emphasis = paragraph.runs.iter().flat_map(|run| run.places.iter()).nth(11);
        assert_eq!(emphasis, Some(&Some(Place::on(3, 12))));
    }

    #[test]
    fn a_value_of_the_front_matter_is_prose() {
        let output = read(
            &apply_to_document("---\ntitle: A fine title\nlayout: post\n---\n\nBody text.\n", &[], &[]),
            &[],
            &Tags::default(),
        );
        assert_eq!(
            block_summaries(&output),
            [
                (Scope::FrontMatter, "A fine title".to_string()),
                (Scope::FrontMatter, "post".to_string()),
                (Scope::Paragraph, "Body text.".to_string())
            ]
        );
        assert_eq!(output.blocks[0].runs[0].places[0], Some(Place::on(2, 7)));
    }

    #[test]
    fn an_html_comment_reaches_the_markup_of_its_line() {
        let output =
            read(&apply_to_document("Text.\n\n<!-- tersely-off: -->\n\nMore.\n", &[], &[]), &[], &Tags::default());
        assert_eq!(
            output.markup.get(&LineNumber::new(3)).map(Vec::as_slice),
            Some(["<!-- tersely-off: -->".to_string()].as_slice())
        );
        assert_eq!(block_summaries(&output).len(), 2);
    }

    #[test]
    fn a_code_block_is_skipped_and_a_table_produces_no_block() {
        let output = read(
            &apply_to_document("```\nlet x = 1;\n```\n\n| a | b |\n|---|---|\n| c | d |\n\nAfter.\n", &[], &[]),
            &[],
            &Tags::default(),
        );
        assert_eq!(block_summaries(&output), [(Scope::Paragraph, "After.".to_string())]);
        assert!((1..=3).all(|line| output.skips.get(&LineNumber::new(line)) == Some(&Skip::Code)));
    }

    #[test]
    fn a_block_pattern_matches_the_whole_file_and_a_token_pattern_a_line() {
        let text = "Keep one.\n\nSKIP BEGIN\nHidden words.\nSKIP END\n\nSee MathOpt now.\n";
        let output = read(
            &apply_to_document(
                text,
                &compile_patterns(&[r"(?s)SKIP BEGIN.*SKIP END"]),
                &compile_patterns(&[r"\bMathOpt\b"]),
            ),
            &[],
            &Tags::default(),
        );
        assert_eq!(
            block_summaries(&output),
            [(Scope::Paragraph, "Keep one.".to_string()), (Scope::Paragraph, "See zzzzzzz now.".to_string())]
        );
        // The places remain those of the file, although the text of the blanked lines is absent.
        assert_eq!(output.blocks[1].runs[0].places[0], Some(Place::on(7, 0)));
    }

    #[test]
    fn the_line_feed_at_the_end_of_a_match_separates_the_paragraphs_around_it() {
        let text = "One is here.\nSKIP BEGIN\nHidden words.\nSKIP END\nTwo is here.\n";
        let output = read(
            &apply_to_document(text, &compile_patterns(&[r"(?s)SKIP BEGIN.*SKIP END\n"]), &[]),
            &[],
            &Tags::default(),
        );
        assert_eq!(
            block_summaries(&output),
            [(Scope::Paragraph, "One is here.".to_string()), (Scope::Paragraph, "Two is here.".to_string())]
        );
        assert_eq!(output.blocks[1].runs[0].places[0], Some(Place::on(5, 0)));
    }

    #[test]
    fn only_a_md_file_in_a_folder_of_the_extension_docc_is_an_article_of_docc() {
        for path in ["A.docc/b.md", "x/A.docc/y/b.md", "A.docc/b.md.in"] {
            assert_eq!(is_docc_article(path), path != "A.docc/b.md.in", "{path}");
        }
        for path in ["A.docc/b.markdown", "A.docc/B.MD", "docc/b.md", ".docc/b.md", "b.md", "A.docc"] {
            assert!(!is_docc_article(path), "{path}");
        }
    }

    #[test]
    fn the_prose_after_a_match_at_the_head_of_a_line_is_not_code() {
        let text = "One.\n\n[skip] After the head.\n\nLEAD Second.\n\n  [skip] Indent stays two.\n\n\u{65e5}\u{672c} Short token.\n";
        let output = read(
            &apply_to_document(
                text,
                &compile_patterns(&[r"\[skip\] ", r"(?m)^LEAD "]),
                &compile_patterns(&[r"\u{65e5}\u{672c}"]),
            ),
            &[],
            &Tags::default(),
        );
        assert_eq!(
            block_summaries(&output),
            [
                (Scope::Paragraph, "One.".to_string()),
                (Scope::Paragraph, "After the head.".to_string()),
                (Scope::Paragraph, "Second.".to_string()),
                (Scope::Paragraph, "Indent stays two.".to_string()),
                (Scope::Paragraph, "zzzzzz Short token.".to_string()),
            ]
        );
        // Each byte that stays retains its place in the file.
        assert_eq!(output.blocks[1].runs[0].places[0], Some(Place::on(3, 7)));
        assert_eq!(output.blocks[2].runs[0].places[0], Some(Place::on(5, 5)));
        assert_eq!(output.blocks[3].runs[0].places[0], Some(Place::on(7, 9)));
    }

    #[test]
    fn a_label_of_the_project_leaves_its_line_and_a_tag_with_an_at_sign_is_text() {
        let tags = Tags::new(&["Guide:", "@see"], &["cause:"]);
        let text = "\u{a0}cause: caf\u{e9}.\nGuide: docs/a.md\n@see a.md is text.\n";
        let output = read(&apply_to_document(text, &[], &[]), &[], &tags);
        assert_eq!(
            block_summaries(&output),
            [(Scope::Paragraph, "\u{a0}caf\u{e9}.".to_string()), (Scope::Paragraph, "@see a.md is text.".to_string())]
        );
        // The text after the label retains the place of its bytes in the file.
        let places: Vec<_> = output.blocks[0].runs.iter().flat_map(|run| run.places.iter().copied()).collect();
        assert_eq!(places.get(2), Some(&Some(Place::on(1, 9))));
    }

    #[test]
    fn a_crlf_file_reads_as_its_lf_form() {
        let tags = Tags::new::<&str>(&["Guide:"], &[]);
        let output =
            read(&apply_to_document("# Title\r\n\r\nOne line\r\nand two.\r\nGuide:\r\n", &[], &[]), &[], &tags);
        assert_eq!(
            block_summaries(&output),
            [(Scope::Heading(1), "Title".to_string()), (Scope::Paragraph, "One line|and two.".to_string())]
        );
        assert!(output.blocks.iter().flat_map(|block| &block.runs).all(|run| !run.text.contains('\r')));
    }
}
