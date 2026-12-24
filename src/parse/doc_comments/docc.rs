// SPDX-License-Identifier: MIT AND Apache-2.0 WITH Swift-exception
//! This module is the reader of the doc comments of Swift, Objective-C and Objective-C++.
//!
//! DocC reads such a comment in four steps, and the reader follows each of them.
//! `text.rs` removes the comment markers, the margin and the indent from the lines, as the compiler and DocC do.
//! `block_directive_parser.rs` ports the first phase of the parser of block directives in swift-markdown.
//! That phase splits the lines into runs of Markdown, block directives and Doxygen commands.
//! `comrak` 1.4.0 reads each run, as the second phase does with swift-cmark (cmark-gfm 0.29.0.gfm.13).
//! The dialect of swift-markdown is GFM with tables, strikethrough and task lists.
//! `README.md` lists the two inputs where `comrak` and swift-cmark differ.
//! Then `callout.rs` and `markdown.rs` recognize the callouts and the asides on the tree.
//! `TaggedListItemExtractor` of swift-docc and `Aside.swift` of swift-markdown do the same.
//!
//! A byte that the text calls markup has no run in a block, and each other byte of a block retains its source place.
//! Where a comment says that a tool shows a quirk, a run of that tool on such an input produces the value.
//!
//! This file ports code of Swift, swift-markdown and swift-docc (Apache License 2.0), and Tersely changed it.
//!
//! The text below, from `docc/README.md`, states the places of prose that this reader extracts and how it reads them.
#![doc = include_str!("docc/README.md")]

mod block_directive_parser;
mod callout;
mod markdown;
mod text;

#[cfg(test)]
mod tests;

use std::ops::Range;

use crate::parse::extract::Comment;
use crate::parse::ir::blocks::{Block, Kind, ReaderOutput, Run, mark_literal, push};
use crate::parse::ir::map::{Place, Scope};
use crate::parse::markdown::Source;
use crate::parse::nesting::{self, NestingOverflow};
use crate::text::position::{ByteInLine, LineNumber};

use super::{MatchCase, ProjectTags, TagList};
use block_directive_parser::{Directive, Doxygen, Piece};
use callout::classify;
use markdown::BlockContext;
use text::Text;

/// This enum classifies the description of a callout that the project names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Content {
    Prose,
    Code,
    Ignore,
}

/// Reports whether DocC reads `name` as a callout of its own, with any case.
/// A tag of the project with such a name is an error of the configuration.
pub(crate) fn reads(name: &str) -> bool {
    classify(name, &ProjectTags::default()).is_some()
}

/// Returns how the project classifies the description of the callout `lower`, a name in lowercase.
/// DocC compares the names of its callouts case insensitively, and the project names do the same.
pub(super) fn listed(tags: &ProjectTags, lower: &str) -> Option<Content> {
    tags.list_of(lower, MatchCase::Lowercase).map(|list| match list {
        TagList::Prose => Content::Prose,
        TagList::Code => Content::Code,
        TagList::Ignore => Content::Ignore,
    })
}

/// Returns the blocks of the doc comment `comment` of Swift, Objective-C or Objective-C++.
/// The comment opens with `///` or `/**`, or with `//!` or `/*!` in Objective-C or Objective-C++.
/// `tags` contains the callouts that the project adds.
pub(crate) fn read(comment: &Comment, tags: &ProjectTags) -> ReaderOutput {
    let text = text::text_of(comment);
    read_text(&text, tags)
        .unwrap_or_else(|overflow| nesting::comment_output(&comment.lines, overflow, NESTING_CONSTRUCTS))
}

/// Returns the blocks of `source`, an article of a `.docc` folder, which is Markdown that DocC reads whole.
/// A file has no comment marker, margin or indent to remove, so its lines are the lines of the text.
/// The place of each byte is its line in the file and its offset in that line.
/// `file_lines` contains the lines of the file, which provide the column of a finding.
pub(crate) fn read_file(source: Source, file_lines: &[&str], tags: &ProjectTags) -> ReaderOutput {
    let mut lines = Vec::new();
    let mut start = 0;
    for line in source.text.split('\n') {
        let end = start + line.len();
        // The scan closes a directive such as `@Row { Text. }` only if nothing except blanks follows the `}`.
        // The scan does not count a carriage return as a blank, so the range of a line excludes it.
        lines.push(start..end - usize::from(line.ends_with('\r')));
        start = end + 1;
    }
    let text = Text { source, lines };
    read_text(&text, tags).unwrap_or_else(|overflow| nesting::document_output(overflow, file_lines, NESTING_CONSTRUCTS))
}

/// These are the constructs that the reader counts against the limit of nesting.
const NESTING_CONSTRUCTS: &str = "directives, block quotes or lists";

/// Returns the blocks of `text`, or the opener of the first level past the limit of nesting.
fn read_text(text: &Text, tags: &ProjectTags) -> Result<ReaderOutput, NestingOverflow> {
    let lines: Vec<&str> = text.lines.iter().map(|range| &text.source.text[range.clone()]).collect();
    let mut reader = Reader { text, lines: &lines, tags, output: ReaderOutput::default() };
    let nodes = block_directive_parser::scan(&lines)
        .map_err(|opener| NestingOverflow { place: Some(reader.place_of(opener.line_index, opener.range.start)) })?;
    reader.nodes(&nodes, 0, 0, DocumentLevel::Root)?;
    Ok(reader.output)
}

/// These are the directives of DocC that describe a medium to a reader in their argument `alt`.
/// The pages of `Image`, `Video` and `PageImage` document it.
const MEDIA: &[&str] = &["Image", "Video", "PageImage"];

/// This enum marks whether a node is directly under the document root, where callouts apply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DocumentLevel {
    Root,
    Nested,
}

/// This struct is the state of reading one DocC text.
struct Reader<'a> {
    text: &'a Text,
    lines: &'a [&'a str],
    tags: &'a ProjectTags,
    output: ReaderOutput,
}

impl Reader<'_> {
    /// Returns the source place of the byte `offset` of the line at `line_index` in the text.
    fn place_of(&self, line_index: usize, offset: usize) -> Place {
        let base = self.text.lines[line_index].start;
        self.text.source.places[base + offset].unwrap_or_else(|| Place::new(LineNumber::FIRST, ByteInLine::ZERO))
    }

    /// Reads the nodes that the scan found under one parent.
    /// `adjust` is what the parent removes from the lines of its runs.
    /// `depth` is the number of directives around the parent.
    /// `level` indicates whether the parent is the document root, where the callouts apply.
    fn nodes(
        &mut self,
        nodes: &[block_directive_parser::Node],
        adjust: usize,
        depth: usize,
        level: DocumentLevel,
    ) -> Result<(), NestingOverflow> {
        for node in nodes {
            match node {
                block_directive_parser::Node::Run { lines, .. } => {
                    let source = self.source_of(lines, adjust);
                    self.markdown(
                        &source,
                        BlockContext { outer_scope: None, direct_scope: Scope::Paragraph, level },
                        depth,
                    )?;
                }
                block_directive_parser::Node::Directive(directive) => self.directive(directive, depth)?,
                block_directive_parser::Node::Doxygen(command) => self.doxygen(command, depth)?,
            }
        }
        Ok(())
    }

    /// Returns the text of the lines `pieces`, joined with a line feed.
    /// Each line drops at most `adjust` of its leading blanks first.
    /// `convertToRawMarkup` of the parser trims the lines of a run by removing at most that many leading blanks.
    /// `convertToRawMarkup` counts characters, not columns.
    fn source_of(&self, pieces: &[Piece], adjust: usize) -> Source {
        let mut source = Source::default();
        for (index, piece) in pieces.iter().enumerate() {
            if index > 0 {
                source.text.push('\n');
                source.places.push(None);
            }
            let base = self.text.lines[piece.line_index].start;
            let line = self.lines[piece.line_index];
            let mut from = piece.range.start;
            let mut left = adjust;
            while left > 0 && from < piece.range.end && matches!(line.as_bytes()[from], b' ' | b'\t') {
                from += 1;
                left -= 1;
            }
            source.text.push_str(&line[from..piece.range.end]);
            source.places.extend_from_slice(&self.text.source.places[base + from..base + piece.range.end]);
        }
        source
    }

    /// Reads a block directive, including its arguments and its content.
    /// The `@`, the name, the parentheses and the braces are markup, and so are the arguments, except two.
    /// The rest of the line of a directive that has neither is prose.
    /// The argument `alt` of `Image`, `Video` and `PageImage` describes the medium.
    /// The name of a `Tab` labels its content.
    /// The content of any directive is Markdown that stays prose, as the rows of directives in `README.md` say.
    /// DocC documents the content of some directives, and the others contain no value and no reference.
    fn directive(&mut self, directive: &Directive, depth: usize) -> Result<(), NestingOverflow> {
        let name = &self.lines[directive.name.line_index][directive.name.range.clone()];
        for argument in block_directive_parser::arguments(self.lines, &directive.arguments) {
            let text = |range: &Range<usize>| &self.lines[argument.value.line_index][range.clone()];
            let is_alt = argument.name.as_ref().is_some_and(|range| text(range) == "alt");
            let scope = match name {
                _ if MEDIA.contains(&name) && is_alt => Scope::AltText,
                "Tab" if argument.name.is_none() => Scope::Paragraph,
                _ => continue,
            };
            self.output.blocks.push(Block::of_runs(scope, self.runs_of(&argument.value)));
            // `arguments` allows one unnamed argument per line segment, and `@Tab` has only one name.
            if scope == Scope::Paragraph {
                break;
            }
        }
        if let Some(tail) = directive.tail.as_ref() {
            // The rest of a line that opens a directive with no `(` and no `{` is Markdown, as the line of a run is.
            let source = self.source_of(std::slice::from_ref(tail), 0);
            self.markdown(
                &source,
                BlockContext { outer_scope: None, direct_scope: Scope::Paragraph, level: DocumentLevel::Nested },
                depth,
            )?;
        }
        self.nodes(&directive.children, directive.indentation(), depth + 1, DocumentLevel::Nested)
    }

    /// Returns the bytes of `piece`, the argument of a directive, as literal prose with their places.
    fn runs_of(&self, piece: &Piece) -> Vec<Run> {
        let mut runs = Vec::new();
        let base = self.text.lines[piece.line_index].start;
        for (offset, ch) in self.lines[piece.line_index][piece.range.clone()].char_indices() {
            push(&mut runs, Kind::Prose, ch, self.text.source.places[base + piece.range.start + offset]);
        }
        mark_literal(&mut runs);
        runs
    }

    /// Reads a Doxygen command: the head is markup, and the description is Markdown.
    /// The description ends at a blank line, at another command or at a directive, which the scan has decided.
    /// The description of each command is a paragraph, also that of `@note`.
    /// swift-markdown reads `@note` as `DoxygenNote` and not as a block quote.
    /// Only the renderer of DocC creates an aside from it (`visitDoxygenNote`), and a reader follows no rendering.
    fn doxygen(&mut self, command: &Doxygen, depth: usize) -> Result<(), NestingOverflow> {
        let source = self.source_of(&command.lines, command.indentation());
        self.markdown(
            &source,
            BlockContext { outer_scope: None, direct_scope: Scope::Paragraph, level: DocumentLevel::Nested },
            depth,
        )
    }

    /// Reads the Markdown of one run with `comrak`, and adds its blocks.
    fn markdown(&mut self, source: &Source, ctx: BlockContext, depth: usize) -> Result<(), NestingOverflow> {
        markdown::read_run(source, ctx, depth, self.tags, &mut self.output)
    }
}
