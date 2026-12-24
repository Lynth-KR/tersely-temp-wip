// SPDX-License-Identifier: MIT
//! This module contains the readers of doc comments, one for each doc format.
//! Each reader accepts a doc comment from `extract` and produces its blocks.
//!
//! The text below, from `doc_comments/README.md`, states the rules that every reader follows.
#![doc = include_str!("doc_comments/README.md")]

mod clang_lines;
pub(crate) mod custom;
pub(crate) mod dartdoc;
pub(crate) mod docc;
pub(crate) mod docstring;
pub(crate) mod doxygen;
pub(crate) mod godoc;
pub(crate) mod javadoc;
pub(crate) mod jsdoc;
pub(crate) mod kdoc;
pub(crate) mod luacats;
pub(crate) mod phpdoc;
pub(crate) mod pshelp;
pub(crate) mod rustdoc;
pub(crate) mod scaladoc;
pub(crate) mod table;
mod tags;
pub(crate) mod typedoc;
pub(crate) mod xmldoc;
pub(crate) mod yard;
pub(crate) mod zigdoc;

pub(crate) use table::{DOCC, DirectiveSyntax, Format, ReaderDispatch};
pub(crate) use tags::{DocTags, MatchCase, ProjectTags, TagList};

use crate::outcome::diagnostic::{Finding, Severity};
use crate::parse::extract::{Line, column_in};
use crate::parse::ir::map::Place;

/// Returns the finding `malformed-doc-comment` with `message` at `place`, one of `lines`.
/// The column counts characters: those of the line before the comment, and those of the comment before `place`.
pub(crate) fn malformed_finding<'a>(
    lines: impl IntoIterator<Item = &'a Line>,
    place: Place,
    message: String,
) -> Finding {
    Finding::new(place.line, "malformed-doc-comment", message, Severity::Error, column_in(lines, place))
}
