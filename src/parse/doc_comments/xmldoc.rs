// SPDX-License-Identifier: MIT
//! This module is the reader of the XML doc comments of C#.
//!
//! It reads a comment in three steps.
//! First it strips the margin, as Annex D.2 of the C# standard says, and retains the source place of each byte.
//! Then `roxmltree` parses the text.
//! A comment that is not well-formed XML produces a finding and no block.
//! Last, each element produces its blocks.
//! The reader reads the text between the elements from the comment itself.
//!
//! The text below, from `xmldoc/README.md`, states the places of prose that the reader extracts and how it reads them.
#![doc = include_str!("xmldoc/README.md")]

mod blocks;
mod entities;
mod text;
mod xml;

#[cfg(test)]
mod tests;

use super::ProjectTags;
use crate::outcome::diagnostic::{Finding, Severity};
use crate::parse::extract::{Comment, column_in};
use crate::parse::ir::blocks::ReaderOutput;
use crate::parse::ir::map::Place;
use crate::parse::markdown::Source;
use crate::parse::nesting::{self, NestingOverflow};
use crate::text::position::{CharColumn, LineNumber};

/// These are the elements that the reader assigns a reading of their own, as `blocks::Projector::role` does.
const ELEMENTS: &[&str] = &[
    "summary",
    "remarks",
    "returns",
    "value",
    "param",
    "typeparam",
    "exception",
    "permission",
    "safety",
    "example",
    "para",
    "list",
    "item",
    "listheader",
    "term",
    "description",
    "code",
    "br",
    "c",
    "tt",
    "b",
    "i",
    "u",
    "see",
    "a",
    "paramref",
    "typeparamref",
    "seealso",
    "inheritdoc",
    "include",
];

/// Reports whether the reader reads `name` as an element of the documentation of C#.
/// A tag of the project with such a name is an error of the configuration.
pub(crate) fn reads(name: &str) -> bool {
    ELEMENTS.contains(&name)
}

/// Returns the blocks of the doc comment `comment`, with the elements that `tags` adds.
/// The comment opens with `///` or `/**`, also after code on its line.
/// A comment whose XML is not well-formed produces a finding and no block.
pub(crate) fn read(comment: &Comment, tags: &ProjectTags) -> ReaderOutput {
    let source = text::source_of(comment);
    let fragment = xml::Fragment::new(&source.text);
    let document = match fragment.parse() {
        Ok(document) => document,
        Err(fault) => {
            let finding = fault_finding(comment, &source, &fault);
            return ReaderOutput { findings: vec![finding], ..ReaderOutput::default() };
        }
    };
    if let Some(offset) = fragment.nesting_overflow_offset(&document) {
        let overflow = NestingOverflow { place: source.place_near(offset) };
        return nesting::comment_output(&comment.lines, overflow, "tags");
    }
    blocks::project(&source, &fragment, &document, tags)
        .unwrap_or_else(|overflow| nesting::comment_output(&comment.lines, overflow, "tags, block quotes or lists"))
}

/// Returns the finding `malformed-doc-comment` for the first fault `fault` of the text of `comment`.
/// The compiler warns CS1570 for such a comment and omits it from the documentation file.
/// A run of `csc` 4.8 (.NET SDK 8.0.100) with `/doc` on a malformed comment shows this behavior.
/// The author can fix such a comment, and the compiler omits the whole of it, so the finding is an error.
fn fault_finding(comment: &Comment, source: &Source, fault: &xml::Fault) -> Finding {
    let place = fault_place(source, fault.offset);
    let first_line_number = comment.lines.first().map_or(LineNumber::FIRST, |line| line.number);
    let (line_number, column) =
        place.map_or((first_line_number, CharColumn::FIRST), |place| (place.line, column_in(&comment.lines, place)));
    Finding::new(line_number, "malformed-doc-comment", fault.message.clone(), Severity::Error, column)
}

/// Returns the place of the byte `offset` of `source`.
/// A byte that has no place, such as the line feed between two lines, uses the place of the next byte.
/// The end of the text uses the place after its last byte.
fn fault_place(source: &Source, offset: usize) -> Option<Place> {
    if let Some(place) = source.places.get(offset..).and_then(|rest| rest.iter().flatten().next()) {
        return Some(*place);
    }
    let (byte_offset, place) = source
        .places
        .iter()
        .enumerate()
        .rev()
        .find_map(|(byte_offset, place)| place.map(|place| (byte_offset, place)))?;
    let char_len = source.text.get(..=byte_offset).and_then(|text| text.chars().next_back()).map_or(1, char::len_utf8);
    Some(Place::new(place.line, place.offset + char_len))
}
