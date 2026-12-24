// SPDX-License-Identifier: MIT
//! This module is the reader of the YARD comments of Ruby.
//!
//! The text below, from `yard/README.md`, describes the places of prose that the reader accepts and how it reads them.
#![doc = include_str!("yard/README.md")]
#![expect(clippy::doc_markdown, reason = "README.md uses the plain tool name RDoc")]

mod commonmark;
mod default_factory;
mod docstring_parser;

use super::ProjectTags;

use crate::parse::extract::Comment;
use crate::parse::ir::blocks::ReaderOutput;
use crate::parse::nesting;

/// Reports whether YARD reads `name` as a tag or a directive of its own.
/// A tag of the project with such a name is an error of the configuration.
pub(crate) fn reads(name: &str) -> bool {
    default_factory::builtin_tag(name, default_factory::TagKind::Tag).is_some()
        || default_factory::builtin_tag(name, default_factory::TagKind::Directive).is_some()
}

/// Returns the blocks of the YARD doc comment `comment`.
///
/// This function ports comment prefix stripping and docstring parsing from YARD 0.9.47
/// (`YARD::Parser::Ruby::RubyParser#insert_comments` and `YARD::DocstringParser#parse`).
pub(crate) fn read(comment: &Comment, tags: &ProjectTags) -> ReaderOutput {
    let source = docstring_parser::text_of(comment);
    let mut output = ReaderOutput::default();
    match docstring_parser::parse_docstring(comment, &source, tags, 0, &mut output) {
        Ok(()) => output,
        Err(overflow) => nesting::comment_output(&comment.lines, overflow, "tags, directives, block quotes or lists"),
    }
}

#[cfg(test)]
mod tests;
