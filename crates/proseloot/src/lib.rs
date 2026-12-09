// SPDX-License-Identifier: MIT
//! Proseloot reads a file into the prose of its comments, doc comments and documents.
//! Each byte of that prose keeps its source place.
//! A caller reaches it only through the items that this file re-exports.

mod comments;
mod document;
mod error;
mod glob;
mod ignores;
mod markdown;
mod prose;
mod read;
mod roles;
mod text;
mod tokens;

// Reading: from a file kind, its text and the options to what a caller reads, and from that to a `ProseMap`.
pub use comments::classify::blocks;
pub use comments::doc_formats::{DocStyle, DocstringStyle, JsDocStyle, LuaDocStyle, RubyDocStyle, ScaladocStyle};
pub use comments::extract::{comments_of, language_of, readable};
pub use document::ensure_placeable;
pub use error::Error;
pub use ignores::{IgnorePattern, compile_ignore_patterns};
pub use markdown::{
    directive_comments, hard_break_lines, inline_directive_lines, is_document, is_markdown, is_rst, lead_free,
    strip_inline_directives,
};
pub use prose::{Format, Source, comment_format, read_segments};
pub use read::{CodeRead, DocumentRead, ReadOptions, read_code, read_document, read_markdown};
pub use roles::{RoleRow, role_rows};
pub use text::Tags;

// The model: what a reader makes and the rules read.
pub use comments::classify::{Classified, NotProseReason};
pub use document::{LineSpan, Piece, ProseList, ProseMap, Scope, Segment, Span, Tag, Unit, markdown_segment};
pub use prose::markdown::shape;

// Comment syntax, for the fix and the rules that rewrite or measure a comment line.
pub use comments::extract::{Comment, DOCSTRING, Language, is_c_block};
pub use markdown::HARD_BREAK_RE;
pub use text::{
    CONTINUATION_LEAD_RE, LINE_LEAD_RE, LIST_ITEM_RE, blank_spans, char_column, directive_find_first,
    directive_find_ranges, directive_strip_all, is_license, replace_spans_with_code,
};

// Code tokens, for the check of the changes that edit only comments.
pub use tokens::{Syntax, code_lines, parse_code};

pub use glob::glob_matches;

// What a caller builds units and maps with, and what its tests build them with.
pub use document::{Place, RawLine, places_of};
pub use prose::markdown::Markdown;
pub use prose::sentences::sentences;
pub use text::TagKind;

#[expect(clippy::expect_used, reason = "compiled once from a static literal regex pattern")]
fn compile_regex(pattern: &str) -> regex::Regex {
    regex::Regex::new(pattern).expect("valid static regex")
}

#[expect(clippy::expect_used, reason = "compiled once from a static literal fancy-regex pattern")]
fn compile_fancy_regex(pattern: &str) -> fancy_regex::Regex {
    fancy_regex::Regex::new(pattern).expect("valid static fancy-regex")
}
