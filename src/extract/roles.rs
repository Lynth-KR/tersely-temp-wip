// SPDX-License-Identifier: MIT
//! Gives the rows of the comment blocks of a file as their readers read them, for the dump of `tersely debug roles`.

use std::collections::HashMap;

use serde::Serialize;

use super::comments::classify::read_rows;
use super::comments::doc_formats::Role;
use super::document::widen;
use super::read::{CodeRead, ReadOptions};
use super::text::char_column;

/// This struct is a row of a comment block as the dump shows it.
#[derive(Serialize)]
pub(crate) struct RoleRow {
    /// This is the 1-based line number.
    pub(crate) line: usize,
    /// This is the index of the comment block in the file.
    pub(crate) block: usize,
    /// This is the name of the reader, or `comment` for a comment that no doc format reads.
    pub(crate) format: &'static str,
    pub(crate) role: Option<&'static str>,
    /// This is the 1-based character column where the prose starts, or `null` for a row without prose.
    pub(crate) start: Option<usize>,
    pub(crate) source: String,
    /// This is the text that the reader gives.
    pub(crate) text: String,
    /// This is the text of the row in the Markdown that the reader gets, or `null` when the row is not in it.
    pub(crate) markdown: Option<String>,
}

const fn role_name(role: Role) -> &'static str {
    match role {
        Role::Prose => "prose",
        Role::Markup => "markup",
        Role::Code => "code",
    }
}

/// Returns each row of each comment block of `code`, in the order of the blocks.
pub(crate) fn role_rows(code: &CodeRead, options: &ReadOptions<'_>) -> Vec<RoleRow> {
    let rows = read_rows(&code.lines, &code.comments, &code.directives, options.tags, code.language, options.doc_style);
    let markdown: HashMap<usize, &str> = code
        .classified
        .segments
        .iter()
        .flat_map(|segment| segment.pieces.iter())
        .map(|piece| (piece.line, piece.text.as_str()))
        .collect();
    rows.iter()
        .map(|read| {
            let row = &read.row;
            let line = code.lines.get(row.number - 1).map_or("", String::as_str);
            let start = match row.role {
                Some(Role::Prose) if !row.blank() => {
                    let (_, places) = row.apply_start();
                    places.first().copied().flatten().map(|offset| char_column(line, widen(offset)))
                }
                _ => None,
            };
            RoleRow {
                line: row.number,
                block: read.block,
                format: read.format,
                role: row.role.map(role_name),
                start,
                source: line.to_string(),
                text: row.text.clone(),
                markdown: markdown.get(&row.number).map(|text| (*text).to_string()),
            }
        })
        .collect()
}
