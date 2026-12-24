// SPDX-License-Identifier: MIT
//! This module is the reStructuredText grammar of the parse layer: it ports the parser of docutils and produces blocks.
//!
//! The port produces the kind of each byte of the text.
//! It reads the directives that Sphinx adds and the info fields of its Python domain too.
//! Document readers call `read_document_without`.
//! The docstring reader passes the lines of the Sphinx style to `run_document`.
//!
//! The text below, from `rst/prose.md`, states the places of prose that the port accepts and how it reads them.
#![doc = include_str!("rst/prose.md")]

mod directives;
mod explicit;
mod fields;
pub(crate) mod inliner;
mod punctuation_chars;
pub(crate) mod roles;
mod roman_numerals;
pub(crate) mod statemachine;
pub(crate) mod states;
mod tables;
mod unicode;

use crate::parse::ir::blocks::ReaderOutput;
use crate::parse::ir::map::Place;
use crate::parse::line_opening::{TagKind, TagMatch, Tags};
use crate::parse::nesting::{self, NestingOverflow};
use crate::text::position::{ByteInLine, LineNumber};

use crate::parse::pytext::Line;
use roles::DefaultRole;
use statemachine::{Machine, Node, StringList};
use states::{FieldMode, Memo, MetadataMode, Opener, State};

/// Returns the blocks of the whole reStructuredText file `text`.
/// The file has no quotation marks and no margin, and it receives no section of napoleon.
/// A label of `tags` that opens a line leaves the line before docutils reads it, as in a Markdown file.
/// A line tag consumes its whole line.
/// A paragraph tag consumes only its label, so the text after it retains its places.
/// `default_role` is the role that the project declares for text in one pair of backquotes with no role.
#[cfg(test)]
pub(crate) fn read_document(text: &str, tags: &Tags, default_role: Option<&str>) -> ReaderOutput {
    read_document_without(text, &[], tags, default_role)
}

/// Returns the blocks of the reStructuredText file `text`, as `read_document` does.
/// `blanked_ranges` contains the byte span of each match of an ignore pattern that became spaces in `text`.
/// This function removes the blanks of a match at the head of a line, and the blanks after it, before docutils reads
/// the line.
/// The indent of the file stays.
/// docutils reads an indent as structure, and blanks retained there convert the line before into a term or the line
/// itself into a block quote.
pub(crate) fn read_document_without(
    text: &str,
    blanked_ranges: &[std::ops::Range<usize>],
    tags: &Tags,
    default_role: Option<&str>,
) -> ReaderOutput {
    // A line ends at a line feed only.
    // `string2lines` of `docutils/statemachine.py` also ends a line at each character that `str.splitlines` splits at.
    // Those characters are a lone carriage return, `\x1c` to `\x1e`, `\x85`, `\u{2028}` and `\u{2029}`.
    // The reader retains those characters as whitespace inside a line.
    let mut raw_lines: Vec<&str> = text.split('\n').collect();
    if text.is_empty() || text.ends_with('\n') {
        raw_lines.pop();
    }
    let mut lines = Vec::with_capacity(raw_lines.len());
    let mut line_start = 0;
    for (index, raw_line) in raw_lines.iter().enumerate() {
        let number = u32::try_from(index + 1).unwrap_or(u32::MAX);
        // docutils decodes a file as `utf-8-sig` (`Input.determine_encoding_from_data` in `docutils/io.py`).
        // So the byte order mark at the start of the file is not text of the first line.
        // The bytes after it retain their places.
        let (content, start_offset) = match raw_line.strip_prefix('\u{feff}').filter(|_| index == 0) {
            Some(rest) => (rest, ByteInLine::new(raw_line.len() - rest.len())),
            None => (*raw_line, ByteInLine::ZERO),
        };
        let line = match tags.label_of(content) {
            Some(TagMatch { kind: TagKind::Line, .. }) => Line::source("", number, start_offset),
            Some(TagMatch { kind: TagKind::Paragraph, rest }) => {
                let indent = content.len() - content.trim_start().len();
                let mut line = Line::source(&content[..indent], number, start_offset);
                let tail = Line::source(rest, number, start_offset + (content.len() - rest.len()));
                line.text.push_str(&tail.text);
                line.cells.extend(tail.cells);
                line
            }
            None => Line::source(content, number, start_offset),
        };
        let start = line_start;
        line_start += raw_line.len() + 1;
        let line =
            remove_lead_blanks(line, |offset| blanked_ranges.iter().any(|span| span.contains(&(start + offset))));
        // `Parser.parse` of `docutils/parsers/rst/__init__.py` calls `string2lines` with `convert_whitespace=True`,
        // which converts a vertical tab and a form feed into a space.
        let normalized_text: String =
            line.text.chars().map(|ch| if ch == '\u{b}' || ch == '\u{c}' { ' ' } else { ch }).collect();
        let line = Line { text: normalized_text, ..line };
        lines.push(line.expand_tabs().rstrip());
    }
    let mut memo = Memo::new(MetadataMode::Enabled);
    memo.default_role = default_role.map(str::to_string).map_or_else(DefaultRole::default, DefaultRole::Declared);
    run_document(&mut memo, StringList::new(lines), FieldMode::Plain);
    match memo.nesting_overflow {
        Some(opener) => nesting_overflow_output(opener, &raw_lines),
        // The inliner links the bare URLs of docutils and provides them as code, so the unit step masks none.
        None => ReaderOutput { links_bare_urls: true, ..memo.output },
    }
}

/// Returns `line` without the blanks of a match at its head and without the blanks after them.
/// `is_blank_offset` accepts the byte offset in the source line of each blank of a match.
/// The blanks after a match separated it from the text, so they are not an indent.
fn remove_lead_blanks(mut line: Line, is_blank_offset: impl Fn(usize) -> bool) -> Line {
    let leading_len = line.text.len() - line.text.trim_start_matches([' ', '\t']).len();
    let match_start = line.cells[..leading_len]
        .iter()
        .position(|cell| cell.place.is_some_and(|place| is_blank_offset(place.offset.get())));
    if let Some(match_start) = match_start {
        line.text.drain(match_start..leading_len);
        line.cells.drain(match_start..leading_len);
    }
    line
}

/// Returns what a reader of docutils produces for a text that nests more than `MAX_LEVELS` levels.
/// `opener` is the first construct past the limit.
/// `lines` are the lines of the file, which provide the column of that construct.
/// The text produces no block, because a deeper parse needs more stack than the process has.
pub(crate) fn nesting_overflow_output(opener: Opener, lines: &[&str]) -> ReaderOutput {
    let line_number = LineNumber::new(usize::try_from(opener.line_number).unwrap_or(1));
    let place = opener.place.unwrap_or(Place { line: line_number, offset: ByteInLine::ZERO });
    let overflow = NestingOverflow { place: Some(place) };
    nesting::document_output(overflow, lines, "directives, block quotes or lists")
}

/// Runs the machine of the document on `lines`: the states of `states.py` with the titles of the document.
/// A docstring runs it too.
/// autodoc parses the docstring of an object with titles (`parse_generated_content` in
/// `sphinx/ext/autodoc/_directive.py`, Sphinx 9.2.0), and `nested_parse_to_nodes` assigns it title styles of its own.
/// So the titles of a docstring open sections at the top level, and the first style is level 1.
pub(crate) fn run_document(memo: &mut Memo, lines: StringList, field_mode: FieldMode) {
    let mut machine = Machine::new(memo, State::Body);
    machine.match_titles = true;
    machine.node = Node::Section;
    machine.field_mode = field_mode;
    machine.run(lines, 0);
}

#[cfg(test)]
pub(crate) mod tests;
