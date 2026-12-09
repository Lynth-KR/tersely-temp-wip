// SPDX-License-Identifier: MIT
//! This module reads a reStructuredText file as one docstring, as the docstring reader of Sphinx reads it.
//!
//! The docstring reader decides which rows are prose, markup and code.
//! The prose rows make segments, which the Markdown format reads as it reads a comment.
//! A comment of the form `.. tersely: ...` is a directive.
//! It is in `View::html`, as the HTML comment of Markdown is.

use crate::extract::comments::classify::dedent_pieces;
use crate::extract::comments::doc_formats::docstring::Docstring;
use crate::extract::comments::doc_formats::{DocFormat, DocStyle, DocstringStyle, Role, Row};
use crate::extract::document::{Piece, Segment, View};
use crate::extract::text::Tags;

use super::markdown::Markdown;
use super::{Format, Source};

/// This struct is the format of reStructuredText.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Rst;

impl Format for Rst {
    fn read(&self, source: &Source, view: &mut View) {
        let mut rows = rows_of(source);
        let style = DocStyle { docstring: DocstringStyle::Sphinx, ..DocStyle::default() };
        Docstring.read(&mut rows, &Tags::default(), style);
        for segment in segments_of(&rows, view) {
            Markdown::comment().read(&Source::of(&segment), view);
        }
    }
}

/// Returns a row for each line of `source`, with the place of each byte.
fn rows_of(source: &Source) -> Vec<Row> {
    let mut rows = Vec::new();
    let mut at = 0;
    for (index, text) in source.text.split('\n').enumerate() {
        let places = &source.places[at..at + text.len()];
        let number = places.iter().flatten().next().map_or(index + 1, |place| place.line());
        let columns = places.iter().map(|place| place.map(|place| place.offset)).collect();
        rows.push(Row::new(number, text.to_string(), columns, ""));
        at += text.len() + 1;
    }
    rows
}

/// Returns the segments that the prose rows of `rows` make, and puts each directive comment in `view`.
fn segments_of(rows: &[Row], view: &mut View) -> Vec<Segment> {
    let docstring = Docstring;
    let mut segments = Vec::new();
    let mut pieces: Vec<Piece> = Vec::new();
    let mut blanks: Vec<Piece> = Vec::new();
    let close = |pieces: &mut Vec<Piece>, blanks: &mut Vec<Piece>, segments: &mut Vec<Segment>| {
        blanks.clear();
        if pieces.iter().any(|piece| !piece.text.trim().is_empty()) {
            segments.push(Segment {
                pieces: dedent_pieces(std::mem::take(pieces), 0),
                tag: crate::extract::document::Tag::None,
            });
        }
        pieces.clear();
    };
    for row in rows {
        if row.blank() {
            if !pieces.is_empty() {
                blanks.push(Piece { line: row.number, text: String::new(), columns: Vec::new() });
            }
            continue;
        }
        match row.role {
            Some(Role::Markup) => {
                let text = row.text.trim();
                if text.strip_prefix("..").is_some_and(|rest| rest.trim_start().starts_with("tersely:")) {
                    view.html.insert(row.number, text.to_string());
                }
                close(&mut pieces, &mut blanks, &mut segments);
            }
            Some(Role::Code) => close(&mut pieces, &mut blanks, &mut segments),
            Some(Role::Prose) | None => {
                if row.begin {
                    close(&mut pieces, &mut blanks, &mut segments);
                }
                pieces.append(&mut blanks);
                let (text, columns) = row.apply_start();
                let (text, columns) =
                    docstring.clean(text, columns).unwrap_or_else(|| (text.to_string(), columns.to_vec()));
                pieces.push(Piece { line: row.number, text, columns });
            }
        }
    }
    close(&mut pieces, &mut blanks, &mut segments);
    segments
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extract::document::Scope;
    use crate::extract::document::markdown_segment;
    use crate::extract::prose::read_segments;

    fn read(text: &str) -> View {
        read_segments(&Rst, &[markdown_segment(text.split('\n'))])
    }

    fn units(view: &View) -> Vec<(Scope, &str)> {
        view.units.iter().map(|unit| (unit.scope, unit.text.as_str())).collect()
    }

    #[test]
    fn prose_rows_are_units_and_code_and_markup_are_not() {
        let view = read(
            "A paragraph with ``code`` and a :ref:`link`.\nSecond line.\n\n.. note::\n\n   Inside the note.\n\n::\n\n   literal block\n\n:param x: the x value.\n\n* item one\n* item two\n",
        );
        assert_eq!(
            units(&view),
            [
                (Scope::Paragraph, "A paragraph with **** and a ****.\nSecond line."),
                (Scope::Paragraph, "Inside the note."),
                (Scope::Paragraph, "the x value."),
                (Scope::ListItem, "item one"),
                (Scope::ListItem, "item two"),
            ]
        );
        assert_eq!(view.lists.len(), 1);
    }

    #[test]
    fn each_byte_of_a_unit_keeps_its_place_in_the_file() {
        let view = read("Intro.\n\n.. note::\n\n   Inside the note.\n");
        let unit = &view.units[1];
        let first = unit.places()[0];
        assert_eq!(first.map(|place| (place.line(), place.offset())), Some((5, 3)));
    }

    #[test]
    fn a_comment_that_starts_with_tersely_is_a_directive() {
        let view = read("Text.\n\n.. tersely: off[Modals] quotes a guide\n\nMore.\n\n.. other comment\n");
        assert_eq!(view.html.len(), 1);
        assert_eq!(view.html.get(&3).map(String::as_str), Some(".. tersely: off[Modals] quotes a guide"));
        assert_eq!(units(&view), [(Scope::Paragraph, "Text."), (Scope::Paragraph, "More.")]);
    }
}
