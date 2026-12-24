// SPDX-License-Identifier: MIT
//! This module is the reader of the doc comments of Zig.
//!
//! The extraction, which reads the syntax tree of tree-sitter, provides the comments of the file.
//! The opener of a comment says whether it is a `///` or `//!` token of the Zig 0.17.1 tokenizer,
//! `lib/std/zig/tokenizer.zig`.
//! `forbidden_byte_offset` finds the comment bytes that the tokenizer rejects.
//! Autodoc joins a run of `///` tokens.
//! The reader reads each run that nothing splits as a text of its own.
//! `split-doc-comment` reports a blank line or a plain comment that splits a run.
//! The reader feeds the text of each token to the port of the Markdown parser of Autodoc, as `render_docs` in
//! `lib/docs/wasm/main.zig` does.
//!
//! The text below, from `zigdoc/README.md`, states the places of prose that the reader extracts and how it reads them.
#![doc = include_str!("zigdoc/README.md")]

mod parser;

use std::sync::Arc;

use crate::parse::extract::{Comment, CommentLineOffset};
use crate::parse::ir::blocks::{Block, BlockList, ReaderOutput, Run, Skip};
use crate::parse::ir::map::{Place, Scope};
use crate::parse::nesting;
use crate::text::position::LineNumber;
use parser::{Content, Line, Node, Parser};

/// This is the length of the marker of a doc comment, `///` or `//!`.
/// `render_docs` of Autodoc feeds the parser `tokenSlice(it)[3..]`.
const MARKER_LEN: usize = 3;

/// This struct contains one stripped doc-comment line with its source places and line number.
struct OwnedLine {
    text: String,
    places: Vec<Option<Place>>,
    number: LineNumber,
}

/// Returns the offset in `text` of the first byte that the tokenizer rejects in a comment, or `None`.
/// These are the control characters other than the line feed, and a carriage return that no line feed follows.
/// The line of a comment contains no line feed and no trailing carriage return.
/// The grammar of the reference allows `[\040-\176\200-\377]` in a comment (`non_control_utf8` in
/// `doc/langref/grammar.peg`), so the tokenizer rejects a tab too.
fn forbidden_byte_offset(text: &str) -> Option<usize> {
    text.bytes().position(|byte| matches!(byte, 0x00..=0x09 | 0x0B..=0x1F | 0x7F))
}

/// Returns the blocks of the doc comment `comment` of Zig, a run of `///` tokens or of `//!` tokens.
/// When a comment contains a byte that the tokenizer rejects, it produces a finding and no block.
/// The compiler rejects the file at that byte.
/// A comment that nests more than 100 levels of lists or block quotes also produces a finding and no block.
///
/// The loop feeds each line to the parser, as the loop of `render_docs` does.
/// The `short` mode of `render_docs`, which renders the summary of a declaration, stops at the first empty line.
/// The reader reads the whole text, because each paragraph is a place of prose.
pub(crate) fn read(comment: &Comment) -> ReaderOutput {
    let lines: Vec<&crate::parse::extract::Line> = comment.lines.iter().collect();
    let mut owned_lines: Vec<OwnedLine> = Vec::new();
    for line in &lines {
        let lead = line.text_with_syntax.len() - line.text_with_syntax.trim_start().len();
        let from = CommentLineOffset::new((lead + MARKER_LEN).min(line.text_with_syntax.len()));
        let text = line.text_from(from);
        let line_number = line.number;
        if let Some(at) = forbidden_byte_offset(text) {
            let place = line.place_at(from + at);
            let byte = text.as_bytes()[at];
            let message = format!(
                "the doc comment contains the control character U+{byte:04X}, which the Zig tokenizer rejects in a \
                 comment, so the reader extracts no block from it: remove it"
            );
            let finding = super::malformed_finding(lines.iter().copied(), place, message);
            return ReaderOutput { findings: vec![finding], ..ReaderOutput::default() };
        }
        let places = (0..text.len()).map(|at| Some(line.place_at(from + at))).collect();
        owned_lines.push(OwnedLine { text: text.to_string(), places, number: line_number });
    }
    let mut parser = Parser::default();
    for owned_line in &owned_lines {
        parser.feed_line(&Line { text: &owned_line.text, places: &owned_line.places, number: owned_line.number });
    }
    if let Some(overflow) = parser.nesting_overflow {
        return nesting::comment_output(lines.iter().copied(), overflow, "block quotes or lists");
    }
    build_output(parser)
}

/// Returns the blocks of the text that `parser` collected.
fn build_output(mut parser: Parser) -> ReaderOutput {
    let code_lines = std::mem::take(&mut parser.code_lines);
    let table_lines = std::mem::take(&mut parser.table_lines);
    let nodes = parser.end_input();
    // The parser of Autodoc links a bare `http://` or `https://` URL, and its grammar decides the rest.
    // The text of a link is the exception: `parser.rs` masks each bare URL there as GFM does.
    let mut output = ReaderOutput { links_bare_urls: true, ..ReaderOutput::default() };
    output.skips = code_lines.into_iter().map(|line_number| (line_number, Skip::Code)).collect();
    output.skips.extend(table_lines.into_iter().map(|line_number| (line_number, Skip::Table)));
    let mut walker = Walker { output, lists: Vec::new() };
    walker.walk_container(&nodes, None, ContainerKind::Other);
    walker.output
}

/// This enum indicates whether the children that `Walker::walk_container` visits belong directly to a list item.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ContainerKind {
    ListItem,
    Other,
}

/// This struct converts the nodes of the parser into blocks, as the reader of Markdown converts its events into blocks.
/// A paragraph receives the scope of its outermost list item or block quote, and a heading retains its own.
/// The alt text of each image becomes a block after the block that contains the image.
struct Walker {
    output: ReaderOutput,
    /// This field contains the lists that are open, innermost last.
    lists: Vec<BlockList>,
}

impl Walker {
    /// Adds the blocks of `nodes`, the children of a container.
    /// `outer_scope` is the scope of the outermost list item or block quote.
    /// The outermost list item or block quote sets the scope of the paragraphs in it.
    /// The reader of GFM (`src/parse/markdown/gfm.rs`) uses the same rule.
    /// So the same prose has the same scope in each format.
    /// Autodoc has no scope, because it renders the nesting itself.
    fn walk_container(&mut self, nodes: &[Node], outer_scope: Option<Scope>, container: ContainerKind) {
        let mut previous_paragraph_index: Option<usize> = None;
        for (index, node) in nodes.iter().enumerate() {
            let is_first_list_item_child = container == ContainerKind::ListItem && index == 0;
            let mut paragraph_index = None;
            match node {
                Node::Paragraph(content) => {
                    paragraph_index = Some(self.push_block(outer_scope.unwrap_or(Scope::Paragraph), content));
                }
                Node::Heading(level, content) => {
                    self.push_block(Scope::Heading(*level), content);
                }
                Node::BlockQuote(children) => {
                    self.walk_container(children, outer_scope.or(Some(Scope::BlockQuote)), ContainerKind::Other);
                }
                Node::List(items) => {
                    self.lists
                        .push(BlockList { lead_block_index: previous_paragraph_index, item_block_indices: Vec::new() });
                    for child in items {
                        if let Node::ListItem(children) = child {
                            self.walk_container(
                                children,
                                outer_scope.or(Some(Scope::ListItem)),
                                ContainerKind::ListItem,
                            );
                        }
                    }
                    if let Some(list) = self.lists.pop() {
                        self.output.lists.push(list);
                    }
                }
                Node::ListItem(children) => {
                    self.walk_container(children, outer_scope.or(Some(Scope::ListItem)), ContainerKind::ListItem);
                }
                Node::CodeBlock | Node::Table | Node::TableRow | Node::ThematicBreak => {}
            }
            if is_first_list_item_child
                && let Some(block_index) = paragraph_index
                && let Some(list) = self.lists.last_mut()
            {
                list.item_block_indices.push(block_index);
            }
            previous_paragraph_index = paragraph_index;
        }
    }

    /// Adds a block of the scope `scope` with the runs of `content`, and the alt text of its images after it.
    /// The result is the index of the block.
    fn push_block(&mut self, scope: Scope, content: &Content) -> usize {
        let index = self.output.blocks.len();
        let lead = Arc::new(content.lead.clone());
        self.output.blocks.push(Block { runs: content.runs.clone(), lead: Arc::clone(&lead), ..Block::new(scope) });
        for alt in &content.alts {
            let runs: Vec<Run> = alt.clone();
            self.output.blocks.push(Block { runs, lead: Arc::clone(&lead), ..Block::new(Scope::AltText) });
        }
        index
    }
}

#[cfg(test)]
mod tests;
