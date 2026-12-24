// SPDX-License-Identifier: MIT
//! This module uses `comrak` to read the text of a YARD comment as CommonMark with the extensions of GFM.
//! It also applies YARD's paragraph-local brace reference rules.

use crate::parse::ir::blocks::{Block, Break, Kind, ReaderOutput, Run, push};
use crate::parse::ir::map::{Place, Scope};
use crate::parse::markdown::{Source, gfm};

use crate::parse::nesting::NestingOverflow;

/// This is the Markdown of YARD, which is GFM.
/// In this Markdown, `comrak` passes raw HTML through and decodes no character reference in that HTML.
/// The Markdown parser of YARD 0.9.47 (`hybrid_markdown.rb`) reads no alert, so the marker of an alert is prose.
const MARKDOWN: gfm::Format = gfm::Format { reads_alerts: false, decodes: gfm::decodes_nothing, ..gfm::GFM };

/// This struct stores one character of a parsed block, its kind, and its source place for post-parse inline passes.
#[derive(Clone, Copy, Debug)]
pub(super) struct Cell {
    pub(super) ch: char,
    pub(super) kind: Kind,
    pub(super) place: Option<Place>,
}

pub(super) fn cells_of(block: &Block) -> Vec<Cell> {
    let mut cells = Vec::new();
    for run in &block.runs {
        if run.kind.is_break() {
            cells.push(Cell { ch: '\n', kind: run.kind, place: None });
            continue;
        }
        let mut at = 0;
        for ch in run.text.chars() {
            cells.push(Cell { ch, kind: run.kind, place: run.places.get(at).copied().flatten() });
            at += ch.len_utf8();
        }
    }
    cells
}

pub(super) fn runs_from_cells(cells: &[Cell]) -> Vec<Run> {
    let mut runs = Vec::new();
    for cell in cells {
        if let Kind::Break(kind) = cell.kind {
            runs.push(if kind == Break::Hard { Run::hard_break() } else { Run::soft_break() });
        } else {
            push(&mut runs, cell.kind, cell.ch, cell.place);
        }
    }
    runs
}

fn is_ruby_ws(ch: char) -> bool {
    matches!(ch, ' ' | '\t' | '\r' | '\n' | '\x0B' | '\x0C')
}

/// Resolves YARD brace references (`{Name}`, `{Name title}`, `include:`, `render:`, escapes) within one block.
///
/// This is `HtmlHelper#resolve_links_in_text` (`html_helper.rb`) of YARD 0.9.47.
/// It runs on the finished HTML, where the look-ahead `(?=\W|.+</|$)` always matches.
/// YARD wraps each rendered block in a closing tag, so `.+</` matches whatever follows the `}`.
pub(super) fn resolve_yard_braces(cells: &mut [Cell]) {
    let len = cells.len();
    let mut i = 0usize;
    while i < len {
        if cells[i].kind != Kind::Prose || cells[i].ch != '{' {
            i += 1;
            continue;
        }
        if i + 1 >= len || (cells[i + 1].kind == Kind::Prose && cells[i + 1].ch == '}') {
            i += 1;
            continue;
        }
        let name_start = i + 1;
        let mut cursor = name_start;
        while cursor < len {
            let c = cells[cursor];
            if c.kind.is_break() || (c.kind == Kind::Prose && (is_ruby_ws(c.ch) || c.ch == '}')) {
                break;
            }
            if c.kind == Kind::Dropped {
                break;
            }
            cursor += 1;
        }
        if cursor == name_start || cursor >= len {
            i += 1;
            continue;
        }
        let name_end = cursor;
        let (close_index, title_start) = if cells[cursor].kind == Kind::Prose && cells[cursor].ch == '}' {
            (cursor, None)
        } else if cells[cursor].kind.is_break() || (cells[cursor].kind == Kind::Prose && is_ruby_ws(cells[cursor].ch)) {
            // This branch matches the optional `\s([^\}]*?\S)` before `}`.
            let title_start = cursor + 1;
            let mut end = title_start;
            let mut closing_brace = None;
            while end < len {
                let c = cells[end];
                if c.kind == Kind::Prose && c.ch == '}' {
                    closing_brace = Some(end);
                    break;
                }
                end += 1;
            }
            let Some(close) = closing_brace else {
                i += 1;
                continue;
            };
            if close == title_start {
                i += 1;
                continue;
            }
            let last_title = cells[close - 1];
            if last_title.kind.is_break() || (last_title.kind == Kind::Prose && is_ruby_ws(last_title.ch)) {
                i += 1;
                continue;
            }
            (close, Some(title_start))
        } else {
            i += 1;
            continue;
        };

        // A rendered block always ends with a closing HTML tag, so `.+</` satisfies `(?=\W|.+</|$)`.
        // The guide ("Customized YARD markup") names the `!`, and `resolve_links_in_text` also reads the backslash that
        // Markdown leaves of `\\`.
        if i > 0 && cells[i - 1].kind == Kind::Prose && matches!(cells[i - 1].ch, '\\' | '!') {
            cells[i - 1].kind = Kind::Dropped;
            i = close_index + 1;
            continue;
        }

        let target: String = cells[name_start..name_end].iter().map(|c| c.ch).collect();
        // `resolve_links_in_text` skips targets starting with `|` so Ruby block parameters `{|x| ...}` stay prose.
        if target.starts_with('|') {
            i = close_index + 1;
            continue;
        }

        if target.starts_with("include:") || target.starts_with("render:") {
            for cell in &mut cells[i..=close_index] {
                if !cell.kind.is_break() {
                    cell.kind = Kind::Dropped;
                }
            }
            i = close_index + 1;
            continue;
        }

        cells[i].kind = Kind::Dropped;
        cells[close_index].kind = Kind::Dropped;
        if let Some(title_start) = title_start {
            for cell in &mut cells[name_start..title_start] {
                if !cell.kind.is_break() {
                    cell.kind = Kind::Dropped;
                }
            }
        } else {
            for cell in &mut cells[name_start..name_end] {
                cell.kind = Kind::Masked;
            }
        }
        i = close_index + 1;
    }
}

/// Parses `source` as CommonMark with the extensions of GFM, with the options of a Markdown file.
/// `level` counts the levels that enclose `source`.
/// A list or block quote that nests past `MAX_LEVELS` is an error that names the opener of that list or block quote.
pub(super) fn blocks(source: &Source, level: usize) -> Result<ReaderOutput, NestingOverflow> {
    let mut output = gfm::blocks_inside(source, MARKDOWN, level)?;
    for block in &mut output.blocks {
        // Image alt text is plain text in an HTML attribute, so YARD brace links do not apply to it.
        if block.scope != Scope::AltText {
            let mut cells = cells_of(block);
            resolve_yard_braces(&mut cells);
            block.runs = runs_from_cells(&cells);
        }
    }
    Ok(output)
}

/// Parses an `@example` title as CommonMark with GFM extensions and YARD braces.
/// This function converts each non-alt-text block into a heading.
/// `level` counts the levels that enclose the title.
pub(super) fn example_title(source: &Source, level: usize) -> Result<ReaderOutput, NestingOverflow> {
    let mut output = blocks(source, level)?;
    for block in &mut output.blocks {
        if block.scope != Scope::AltText {
            block.scope = Scope::Heading(1);
        }
    }
    Ok(output)
}
