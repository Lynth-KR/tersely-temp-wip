// SPDX-License-Identifier: MIT
//! This module limits how deep a comment or a document nests.
//! It reports a text past the limit.
//!
//! Each reader enforces the limit, so that no input exhausts the stack or the time of the process.
//! `docs/rules/nesting-depth.md` states the limit.
//! The converter of GFM (`markdown/gfm.rs`) counts the levels itself.
//! For a text past the limit, it returns no block, except to the reader of Doxygen.
//! The opener of the first level past the limit can be in the body of `\code`.
//! So the reader of Doxygen needs the blocks before that opener.
//! A reader with a grammar of its own, such as XML or reStructuredText, counts its levels as it reads.
//! The reader of DocC walks its own tree of `comrak`.
//! So it calls the count of the converter of GFM (`markdown/levels.rs`).
//! The reader of rustdoc parses Markdown with another parser, so it counts the levels itself.

use crate::outcome::diagnostic::{Finding, Severity};
use crate::parse::extract::{Line, column_in};
use crate::parse::ir::blocks::ReaderOutput;
use crate::parse::ir::map::Place;
use crate::text::position::{CharColumn, CharCount, LineNumber};

/// This constant is the largest number of levels that a reader accepts in a text.
pub(crate) const MAX_LEVELS: usize = 100;

/// This struct marks a text that nests past `MAX_LEVELS`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct NestingOverflow {
    /// This is the place of the opener of the first level past the limit.
    /// It is `None` when no byte of the text has a place.
    pub(crate) place: Option<Place>,
}

/// Returns the finding for a comment whose `constructs` nest past the limit.
/// `constructs` names the kinds of levels that the reader counts.
pub(crate) fn comment_finding<'a>(
    lines: impl IntoIterator<Item = &'a Line>,
    overflow: NestingOverflow,
    constructs: &str,
) -> Finding {
    let mut lines = lines.into_iter().peekable();
    let first_line_number = lines.peek().map_or(LineNumber::FIRST, |line| line.number);
    let (line_number, column) =
        overflow.place.map_or((first_line_number, CharColumn::FIRST), |place| (place.line, column_in(lines, place)));
    finding(line_number, column, constructs)
}

/// Returns what a reader produces for a comment whose `constructs` nest past the limit: the finding and no block.
pub(crate) fn comment_output<'a>(
    lines: impl IntoIterator<Item = &'a Line>,
    overflow: NestingOverflow,
    constructs: &str,
) -> ReaderOutput {
    ReaderOutput { findings: vec![comment_finding(lines, overflow, constructs)], ..ReaderOutput::default() }
}

/// Returns what a reader produces for a document whose `constructs` nest past the limit: the finding and no block.
/// `file_lines` contains the lines of the document, which provide the column of the finding.
pub(crate) fn document_output(overflow: NestingOverflow, file_lines: &[&str], constructs: &str) -> ReaderOutput {
    let (line_number, column) = overflow.place.map_or((LineNumber::FIRST, CharColumn::FIRST), |place| {
        let offset = place.offset.get();
        let text_before = file_lines.get(place.line.index()).and_then(|line| line.get(..offset));
        (place.line, CharColumn::after(CharCount::new(text_before.map_or(offset, |text| text.chars().count()))))
    });
    ReaderOutput { findings: vec![finding(line_number, column, constructs)], ..ReaderOutput::default() }
}

fn finding(line_number: LineNumber, column: CharColumn, constructs: &str) -> Finding {
    let message = format!(
        "the text nests more than {MAX_LEVELS} levels of {constructs}, so the reader extracts no block from it: flatten it"
    );
    Finding::new(line_number, "nesting-depth", message, Severity::Error, column)
}
