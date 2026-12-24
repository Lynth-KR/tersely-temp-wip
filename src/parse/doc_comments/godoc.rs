// SPDX-License-Identifier: MIT AND BSD-3-Clause
//! This module is the reader of the doc comments of Go.
//!
//! It extracts comment text with `CommentGroup.Text` of `go/ast` and parses it with `go/doc/comment`.
//! `Italic` and quotation mark replacement stay off.
//! Imports resolve package names.
//! Every byte retains its source place.
//!
//! The text below, from `godoc/README.md`, states the places of prose that this reader accepts and how it reads them.
#![doc = include_str!("godoc/README.md")]

mod ast;
mod parse;
mod std_pkgs;
#[cfg(test)]
mod testdata;
mod unicode;

use std::ops::Range;
use std::sync::Arc;

use crate::parse::extract::{Comment, GoContext};
use crate::parse::ir::blocks::{Block, BlockLead, BlockList, Kind, ListMarker, ReaderOutput, Run, Skip};
use crate::parse::ir::map::{Place, Scope};
use crate::parse::ir::units::bare_autolinks;

/// A test compares this port with the row of `go/ast` in the table of tool directives.
#[cfg(test)]
pub(in crate::parse) use ast::is_directive;

use ast::{NoteMarker, PackageLookup, comment_group_text};
use parse::{DocBlock, PlacedText, TextNode, parse as parse_doc};

/// Returns the blocks of one Go doc comment group `comments`.
/// `context` provides the file's package, imports, and declared names.
pub(crate) fn read(comments: &[&Comment], context: &GoContext) -> ReaderOutput {
    if comments.is_empty() {
        return ReaderOutput::default();
    }
    let group = comment_group_text(comments);
    let note_markers = group.note_markers;

    let package_lookup = PackageLookup::from_context(context);
    let mut doc = parse_doc(group.lines, Some(&package_lookup));

    // Check the first block before dropping `Code` blocks so a leading code block contains no opening declared name.
    let declaration_line_number =
        comments.last().and_then(|comment| comment.lines.last()).map(|line| line.number.next());
    if let Some(names) = declaration_line_number.and_then(|number| context.declared.get(&number)) {
        mark_opening_name(&mut doc.content, names);
    }

    // `parseText` of the parser links each bare URL by its own grammar (`autoURL`), so the unit step masks none.
    let mut output = ReaderOutput { links_bare_urls: true, ..ReaderOutput::default() };
    let mut last_paragraph_index: Option<usize> = None;

    for block in doc.content {
        match block {
            DocBlock::Heading { prefix, text } => {
                last_paragraph_index = None;
                // The page names no heading level of its own (Headings).
                // `Printer.HeadingLevel` of `go/doc/comment` specifies level 3, but it belongs to the printers.
                // No reader ports a printer (`doc_comments/README.md`, Rendering).
                let mut heading_runs = Vec::new();
                push_placed_text(&mut heading_runs, Kind::Dropped, &prefix, &note_markers);
                // Upstream `parseText` runs with `autoLink` false on a heading, so `parse` emits a plain node without
                // linking URLs.
                // A URL is not prose there either, so the reader masks it as the unit step masks a bare URL elsewhere.
                emit_nodes(&mut heading_runs, text, &note_markers, BareUrlHandling::MaskWithGfm);
                output.blocks.push(Block::of_runs(Scope::Heading(1), heading_runs));
            }
            DocBlock::Paragraph(text) => {
                let mut paragraph_runs = Vec::new();
                emit_nodes(&mut paragraph_runs, text, &note_markers, BareUrlHandling::AlreadyLinked);
                let block_index = output.blocks.len();
                output.blocks.push(Block::of_runs(Scope::Paragraph, paragraph_runs));
                last_paragraph_index = Some(block_index);
            }
            DocBlock::List { items, .. } => {
                // Only the paragraph immediately before a list counts as its lead paragraph.
                let lead_block_index = last_paragraph_index.take();
                let mut item_block_indices = Vec::new();
                for item in items {
                    let mut is_first_block = true;
                    let mut marker_prefix = item.marker_prefix;
                    for paragraph in item.content {
                        let mut item_runs = Vec::new();
                        let marker = marker_prefix.take().and_then(|prefix| {
                            push_placed_text(&mut item_runs, Kind::Dropped, &prefix, &note_markers);
                            list_marker_of(&prefix)
                        });
                        emit_nodes(&mut item_runs, paragraph, &note_markers, BareUrlHandling::AlreadyLinked);
                        let block_index = output.blocks.len();
                        let mut item_block = Block::of_runs(Scope::ListItem, item_runs);
                        if let Some(marker) = &marker {
                            item_block.lead = Arc::new(BlockLead::of_item_runs(&item_block.runs, marker));
                        }
                        output.blocks.push(item_block);
                        // A definition-only item has no paragraph, so only non-empty items join `item_block_indices`.
                        if is_first_block {
                            item_block_indices.push(block_index);
                            is_first_block = false;
                        }
                    }
                }
                output.lists.push(BlockList { lead_block_index, item_block_indices });
            }
            DocBlock::Code { line_numbers, .. } => {
                last_paragraph_index = None;
                for line_number in line_numbers {
                    output.skips.insert(line_number, Skip::Code);
                }
            }
        }
    }

    output
}

/// Returns the list marker whose text and blanks are `prefix`.
fn list_marker_of(prefix: &PlacedText) -> Option<ListMarker> {
    let (start, last) = (prefix.places.first().copied()??, prefix.places.last().copied()??);
    let last_len = prefix.text.chars().next_back().map_or(0, char::len_utf8);
    Some(ListMarker { start, end: last.offset + last_len })
}

/// This enum controls whether plain text needs GFM bare-URL masking after parsing.
#[derive(Clone, Copy, PartialEq, Eq)]
enum BareUrlHandling {
    /// The parser's `autoURL` has already linked bare URLs in this text.
    AlreadyLinked,
    /// The parser did not run `autoURL` here, so bare URLs need GFM masking.
    MaskWithGfm,
}

/// This enum classifies a flattened slice of `TextNode` content before run emission.
enum TextSegment {
    Prose(PlacedText),
    Code(PlacedText),
    Markup(PlacedText),
}

/// When a Go identifier opens `text`, this function returns that identifier.
fn go_identifier(text: &str) -> Option<&str> {
    let first_char = text.chars().next()?;
    if !(unicode::is_letter(first_char) || first_char == '_') {
        return None;
    }
    let end = text
        .char_indices()
        .find(|&(_, ch)| !(unicode::is_letter(ch) || unicode::is_digit(ch) || ch == '_'))
        .map_or(text.len(), |(at, _)| at);
    Some(&text[..end])
}

/// Finds the byte range in `text` of the declared name that opens the doc comment, after an optional `A`, `An`, or
/// `The`.
fn opening_name_range(text: &str, declared_names: &[String]) -> Option<Range<usize>> {
    if declared_names.is_empty() {
        return None;
    }
    // The examples of the page open with `A` and `An`, and the reader accepts `The` too.
    // When the declaration declares both `A` and `Foo`, `// A Foo` marks `Foo`.
    let article_len =
        ["A ", "An ", "The "].iter().find(|prefix| text.starts_with(*prefix)).map_or(0, |prefix| prefix.len());
    if article_len > 0 {
        let leading_spaces = text[article_len..].len() - text[article_len..].trim_start().len();
        let word_start = article_len + leading_spaces;
        if let Some(word) = go_identifier(&text[word_start..])
            && declared_names.iter().any(|name| name == word)
        {
            return Some(word_start..word_start + word.len());
        }
    }
    if let Some(word) = go_identifier(text)
        && declared_names.iter().any(|name| name == word)
    {
        return Some(0..word.len());
    }
    None
}

/// When the first block of `content` contains the opening declared name, this function marks that name as `Masked`.
/// The first block is a paragraph, a heading, or a list, and the name starts its text after an optional `A`, `An`, or
/// `The`.
/// A first code block has no such name.
/// The examples of the page (Types) open the comment with the name in the first sentence of the text.
/// A code block is not a sentence, so a name after it opens nothing.
fn mark_opening_name(content: &mut [DocBlock], declared_names: &[String]) {
    let nodes = match content.first_mut() {
        Some(DocBlock::Heading { text, .. } | DocBlock::Paragraph(text)) => text,
        Some(DocBlock::List { items, .. }) => match items.first_mut().and_then(|item| item.content.first_mut()) {
            Some(text) => text,
            None => return,
        },
        Some(DocBlock::Code { .. }) | None => return,
    };
    let Some(TextNode::Plain(plain_text)) = nodes.first() else {
        return;
    };
    let Some(range) = opening_name_range(&plain_text.text, declared_names) else {
        return;
    };
    // `DocLink` with empty brackets emits `Kind::Masked` with no `Dropped` brackets.
    let TextNode::Plain(plain_text) = nodes.remove(0) else {
        return;
    };
    let mut replacement_nodes = Vec::new();
    if range.start > 0 {
        replacement_nodes.push(TextNode::Plain(plain_text.slice(0..range.start)));
    }
    replacement_nodes.push(TextNode::DocLink {
        open: PlacedText::default(),
        text: plain_text.slice(range.clone()),
        close: PlacedText::default(),
        import_path: String::new(),
        recv: String::new(),
        name: String::new(),
    });
    if range.end < plain_text.text.len() {
        replacement_nodes.push(TextNode::Plain(plain_text.slice(range.end..plain_text.text.len())));
    }
    nodes.splice(0..0, replacement_nodes);
}

/// Converts `nodes` into runs and appends them to `runs`.
/// When `bare_urls` is `BareUrlHandling::MaskWithGfm`, the reader masks bare URLs in plain text with GFM rules.
fn emit_nodes(runs: &mut Vec<Run>, nodes: Vec<TextNode>, note_markers: &[NoteMarker], bare_urls: BareUrlHandling) {
    let mut segments = Vec::new();
    collect_segments(nodes, &mut segments, bare_urls);
    for segment in segments {
        match segment {
            TextSegment::Prose(placed_text) => push_placed_text(runs, Kind::Prose, &placed_text, note_markers),
            TextSegment::Code(placed_text) => push_placed_text(runs, Kind::Masked, &placed_text, note_markers),
            TextSegment::Markup(placed_text) => push_placed_text(runs, Kind::Dropped, &placed_text, note_markers),
        }
    }
}

/// Splits `placed_text` at each bare URL that GFM extended autolinks match and emits each URL as code.
/// `doc_comments/README.md` ("Masked") masks such a URL also in the text of a link, because a URL is not prose there.
fn mask_urls(placed_text: &PlacedText, segments: &mut Vec<TextSegment>) {
    let mut cursor = 0;
    for range in bare_autolinks(&placed_text.text) {
        if cursor < range.start {
            segments.push(TextSegment::Prose(placed_text.slice(cursor..range.start)));
        }
        segments.push(TextSegment::Code(placed_text.slice(range.clone())));
        cursor = range.end;
    }
    if cursor < placed_text.text.len() {
        segments.push(TextSegment::Prose(placed_text.slice(cursor..placed_text.text.len())));
    }
}

fn collect_segments(nodes: Vec<TextNode>, segments: &mut Vec<TextSegment>, bare_urls: BareUrlHandling) {
    for node in nodes {
        match node {
            TextNode::Plain(placed_text) if bare_urls == BareUrlHandling::MaskWithGfm => {
                mask_urls(&placed_text, segments);
            }
            TextNode::Plain(placed_text) => segments.push(TextSegment::Prose(placed_text)),
            // The text of an automatic link is one URL as `autoURL` ends it, and a URL is one word of code.
            TextNode::Link { auto: true, text, .. } => {
                let mut inner_segments = Vec::new();
                collect_segments(text, &mut inner_segments, BareUrlHandling::AlreadyLinked);
                for segment in inner_segments {
                    match segment {
                        TextSegment::Prose(placed_text) | TextSegment::Code(placed_text) => {
                            segments.push(TextSegment::Code(placed_text));
                        }
                        TextSegment::Markup(placed_text) => segments.push(TextSegment::Markup(placed_text)),
                    }
                }
            }
            // `parseLinkedText` calls `parseText` with `autoLink` false on the text of a link (`parse.go`, go1.27.4).
            // So the parser links no URL in it.
            // `doc_comments/README.md` masks a URL in the text of a link as GFM does.
            TextNode::Link { auto: false, open, text, close, .. } => {
                segments.push(TextSegment::Markup(open));
                collect_segments(text, segments, BareUrlHandling::MaskWithGfm);
                segments.push(TextSegment::Markup(close));
            }
            TextNode::DocLink { open, text, close, .. } => {
                segments.push(TextSegment::Markup(open));
                segments.push(TextSegment::Code(text));
                segments.push(TextSegment::Markup(close));
            }
        }
    }
}

/// Appends `placed_text` to `runs` with kind `kind`, splitting at `\n` into `Kind::Break` runs and merging neighbors.
/// This function emits any byte inside a note marker as `Dropped`, regardless of `kind`.
fn push_placed_text(runs: &mut Vec<Run>, kind: Kind, placed_text: &PlacedText, note_markers: &[NoteMarker]) {
    if placed_text.text.is_empty() {
        return;
    }
    let mut start = 0usize;
    let bytes = placed_text.text.as_bytes();
    for (at, &byte) in bytes.iter().enumerate() {
        if byte == b'\n' {
            push_with_note_markers(
                runs,
                kind,
                &placed_text.text[start..at],
                &placed_text.places[start..at],
                note_markers,
            );
            runs.push(Run::soft_break());
            start = at + 1;
        }
    }
    push_with_note_markers(runs, kind, &placed_text.text[start..], &placed_text.places[start..], note_markers);
}

/// Appends one slice of text to `runs`, emitting note-marker characters as `Dropped` and other characters as `kind`.
fn push_with_note_markers(
    runs: &mut Vec<Run>,
    kind: Kind,
    text: &str,
    places: &[Option<Place>],
    note_markers: &[NoteMarker],
) {
    let is_marker_byte = |at: usize| {
        places[at].is_some_and(|place| {
            note_markers.iter().any(|marker| marker.line_number == place.line && marker.range.contains(&place.offset))
        })
    };
    if kind == Kind::Dropped || note_markers.is_empty() {
        push_run_piece(runs, kind, text, places);
        return;
    }
    let mut start = 0usize;
    let mut is_marker_run = false;
    for (at, _) in text.char_indices() {
        if is_marker_byte(at) != is_marker_run {
            push_run_piece(
                runs,
                if is_marker_run { Kind::Dropped } else { kind },
                &text[start..at],
                &places[start..at],
            );
            start = at;
            is_marker_run = !is_marker_run;
        }
    }
    push_run_piece(runs, if is_marker_run { Kind::Dropped } else { kind }, &text[start..], &places[start..]);
}

fn push_run_piece(runs: &mut Vec<Run>, kind: Kind, text: &str, places: &[Option<Place>]) {
    if text.is_empty() {
        return;
    }
    match runs.last_mut() {
        Some(last) if last.kind == kind && !kind.is_break() => {
            last.text.push_str(text);
            last.places.extend_from_slice(places);
        }
        _ => runs.push(Run::new(kind, text.to_string(), places.to_vec())),
    }
}

#[cfg(test)]
mod tests;
