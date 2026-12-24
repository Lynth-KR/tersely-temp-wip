// SPDX-License-Identifier: MIT
//! This module is the reader of the Doxygen comments of C and C++.
//!
//! It reads a comment in four steps.
//! `lines.rs` extracts the text from the lines of the comment.
//! `segments.rs` finds each verbatim block command, such as `\code`, in the GFM blocks of `comrak`.
//! It excludes the body of each such command.
//! `comrak` then reads each stretch outside these bodies again.
//! Only the blocks of these stretches become prose.
//! Finally, `block_writer.rs` reads the commands that `parser.rs` finds in the characters of each block.
//!
//! The comments of C and C++ that open with `///`, `//!`, `/**` or `/*!` serve more tools than Doxygen.
//! Clang checks their commands with `-Wdocumentation`, and clangd shows them on hover.
//! Both use the comment parser of Clang.
//! Projects of today, such as reflect-cpp and Glaze, write the commands and never run Doxygen.
//! So the reader recognizes the commands of the comment parser of Clang.
//!
//! The text below, from `doxygen/README.md`, lists the places of prose that the reader recognizes.
#![doc = include_str!("doxygen/README.md")]

mod block_writer;
mod commands;
mod lines;
mod parser;
mod segments;

use std::collections::BTreeMap;
use std::ops::Range;

use crate::parse::extract::Comment;
use crate::parse::ir::blocks::{Block, BlockList, Kind, ReaderOutput, Skip, Syntax};
use crate::parse::ir::map::{Place, Scope};
use crate::parse::markdown::gfm;
use crate::parse::nesting::{self, NestingOverflow};

use super::{MatchCase, ProjectTags, TagList};
use block_writer::BlockWriter;
use commands::{Class, info};
use lines::text_of;
use parser::Cell;
use segments::{CommentSegment, split_segments};

/// This enum is what a command does to the place of prose where it occurs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CommandRole {
    /// The command ends the place, consumes its arguments, and opens its paragraph with the scope, or no block.
    Block(Option<Scope>),
    /// The command consumes its words, which receive the kind, and the place continues.
    Inline(Kind),
    /// The command consumes nothing, and the place continues.
    Flag,
    /// The command breaks the line in the output, as `\n` does, and the place continues.
    LineBreak,
    /// The command ends the place, and the rest of its line is its text.
    VerbatimLine(VerbatimLineKind),
    /// This variant is a command of the project that is a word of code, with the text in braces right after it.
    Code,
}

/// This enum is what the text of a verbatim line command contains.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum VerbatimLineKind {
    /// The text contains a title of the level, after `words` words of a name.
    Title { words: usize, level: u8 },
    /// The text contains the text of a link, after the name of the page.
    Subpage,
    /// The text contains a caption in double quotation marks.
    Caption,
    /// The text contains names, paths, labels and declarations.
    Plain,
}

/// Returns what the command `name` of the table of Clang does, as `README.md` says.
///
/// The role follows what the documentation of Doxygen assigns to each command:
/// - The paragraph of `\brief`, `\note` and the like is a text of documentation.
///   So is that of `\classdesign` and the like.
/// - The paragraph of `\param` and the like describes a parameter, a type or a value.
///   Its arguments are names and types.
/// - The paragraph of `\li` and `\arg` is an item of a list.
/// - The paragraph of `\author`, `\date`, `\version` and the like is a name, a date, a version or a file.
///   That of `\see` contains references.
/// - The arguments of `\xrefitem` are its key and its titles.
/// - The argument of `\c`, `\p`, `\ref` and the like is code or a reference in a sentence.
///   That of `\a`, `\b`, `\e` and `\em` is an emphasis of a word of the sentence.
/// - The argument of `\anchor`, `\copydoc`, `\relates` and the like is a name that is not part of the sentence.
/// - The line of `\section` and the like is a title after a name.
///   That of `\subpage` is the text of a link to a page.
/// - The quoted caption of `\image` and the like describes a picture.
/// - The line of every other verbatim line command contains names, paths, labels and declarations.
/// - The body of a verbatim block command is code, markup of an output format, a diagram or a formula.
///   It can also be a text that Clang reads as verbatim.
///
/// A name that the table lacks is text, except `{` and `}`.
/// The reader corrects no misspelled name, which Clang does for its warnings, so the misspelling stays in the text,
/// where its author sees it.
fn command_role(name: &str) -> Option<CommandRole> {
    // `\{` and `\}` group members, and the table of Clang lacks them.
    // CLI11 2.7.2, nlohmann/json 3.12.0 and simdjson 5.4.1 use them.
    if matches!(name, "{" | "}") {
        return Some(CommandRole::Flag);
    }
    // The documentation of Doxygen says that `\n` forces a new line, as `<br>` does.
    if name == "n" {
        return Some(CommandRole::LineBreak);
    }
    let command = info(name)?;
    Some(match command.class {
        Class::Block => CommandRole::Block(match name {
            "li" | "arg" => Some(Scope::ListItem),
            "author" | "authors" | "date" | "version" | "headerfile" | "coclass" | "helperclass" | "superclass"
            | "see" | "sa" | "seealso" => None,
            _ => Some(Scope::Paragraph),
        }),
        Class::Inline if command.num_args == 0 => CommandRole::Flag,
        Class::Inline => CommandRole::Inline(match name {
            "c" | "p" | "ref" | "refitem" | "cite" => Kind::Masked,
            "a" | "b" | "e" | "em" => Kind::Prose,
            _ => Kind::Dropped,
        }),
        Class::VerbatimBlock { .. } | Class::VerbatimBlockEnd => CommandRole::Flag,
        Class::VerbatimLine => CommandRole::VerbatimLine(match name {
            "mainpage" => VerbatimLineKind::Title { words: 0, level: 1 },
            "name" => VerbatimLineKind::Title { words: 0, level: 2 },
            "page" | "section" | "defgroup" | "addtogroup" | "weakgroup" => {
                VerbatimLineKind::Title { words: 1, level: 1 }
            }
            "subsection" => VerbatimLineKind::Title { words: 1, level: 2 },
            "subsubsection" => VerbatimLineKind::Title { words: 1, level: 3 },
            "paragraph" => VerbatimLineKind::Title { words: 1, level: 4 },
            "subpage" => VerbatimLineKind::Subpage,
            "image" | "dotfile" | "mscfile" | "diafile" => VerbatimLineKind::Caption,
            _ => VerbatimLineKind::Plain,
        }),
    })
}

/// Returns what the command `name` does: a command of the table first, and then a command of the project.
fn resolve_role(tags: &ProjectTags, name: &str) -> Option<CommandRole> {
    command_role(name).or_else(|| {
        tags.list_of(name, MatchCase::Exact).map(|list| match list {
            TagList::Prose => CommandRole::Block(Some(Scope::Paragraph)),
            TagList::Code => CommandRole::Code,
            TagList::Ignore => CommandRole::VerbatimLine(VerbatimLineKind::Plain),
        })
    })
}

/// Reports whether the reader reads `name` as a command of its own: a name of the table of Clang, `{` or `}`.
/// A tag of the project with such a name is an error of the configuration.
pub(crate) fn reads(name: &str) -> bool {
    command_role(name).is_some()
}

/// This struct pairs a list from one Markdown stretch with the starting index of the blocks of that stretch.
struct StretchList {
    first_block_index: usize,
    list: BlockList,
}

/// Returns the blocks of the doc comment `comment`, with the commands that `aliases` adds.
/// If a stretch outside the verbatim blocks nests more than 100 levels of lists or block quotes, the comment produces
/// no block and a finding.
pub(crate) fn read(comment: &Comment, aliases: &ProjectTags) -> ReaderOutput {
    read_text(comment, aliases)
        .unwrap_or_else(|overflow| nesting::comment_output(&comment.lines, overflow, "block quotes or lists"))
}

/// Returns the blocks of `comment`, or the opener of the first level past the limit of nesting.
fn read_text(comment: &Comment, aliases: &ProjectTags) -> Result<ReaderOutput, NestingOverflow> {
    let text = text_of(comment);
    let source = &text.source;
    // The bytes of one character share its place, and the reversed order retains the offset of the first byte.
    let offset_by_place: BTreeMap<Place, usize> = source
        .places
        .iter()
        .enumerate()
        .rev()
        .filter_map(|(offset, place)| place.map(|place| (place, offset)))
        .collect();
    let segments = split_segments(&text, &offset_by_place, aliases)?;
    let mut writer = BlockWriter::new(aliases, &text, &offset_by_place);
    let mut output = ReaderOutput::default();
    let mut block_ranges: Vec<Range<usize>> = Vec::new();
    let mut stretch_lists: Vec<StretchList> = Vec::new();
    for segment in segments {
        match segment {
            CommentSegment::VerbatimBlock(range) => {
                for offset in range.filter(|&offset| !source.text.as_bytes()[offset].is_ascii_whitespace()) {
                    if let Some(place) = source.places[offset] {
                        output.skips.insert(place.line, Skip::Code);
                    }
                }
            }
            CommentSegment::Markdown { stretch, code_line_numbers, inline_code_ranges } => {
                writer
                    .inline_code_end_by_start
                    .extend(inline_code_ranges.into_iter().map(|range| (range.start, range.end)));
                let mut gfm_output = gfm::blocks(&stretch)?;
                let first_block_index = block_ranges.len();
                for block in std::mem::take(&mut gfm_output.blocks) {
                    let first_block = writer.blocks.len();
                    writer.read_block(&block);
                    // Without this step for each block, the values of two blocks join into one line.
                    let value_text = std::mem::take(&mut writer.value_text);
                    output.add_value_lines(&value_text.text, &value_text.places);
                    block_ranges.push(first_block..writer.blocks.len());
                }
                let gfm_lists = std::mem::take(&mut gfm_output.lists);
                stretch_lists.extend(gfm_lists.into_iter().map(|list| StretchList { first_block_index, list }));
                output.skips.extend(code_line_numbers.into_iter().map(|number| (number, Skip::Code)));
                // The lines of a masked block in a table are a part of the table.
                // So their table skips replace their code skips.
                output.append(gfm_output);
            }
        }
    }
    let mut retained_indices = Vec::with_capacity(writer.blocks.len());
    for mut block in writer.blocks {
        while block.runs.last().is_some_and(|run| run.kind.is_break()) {
            block.runs.pop();
        }
        if block.contains_prose() {
            retained_indices.push(Some(output.blocks.len()));
            output.blocks.push(block);
        } else {
            retained_indices.push(None);
        }
    }
    output.lists = stretch_lists
        .iter()
        .map(|entry| BlockList {
            lead_block_index: entry.list.lead_block_index.and_then(|lead| {
                block_ranges[entry.first_block_index + lead].clone().rev().find_map(|index| retained_indices[index])
            }),
            item_block_indices: entry
                .list
                .item_block_indices
                .iter()
                .filter_map(|&item| {
                    block_ranges[entry.first_block_index + item].clone().find_map(|index| retained_indices[index])
                })
                .collect(),
        })
        .collect();
    Ok(output)
}

/// Returns the characters of `block`, with the byte of the text that each one originates from.
fn cells_of(block: &Block, offset_by_place: &BTreeMap<Place, usize>) -> Vec<Cell> {
    let mut cells = Vec::new();
    for run in &block.runs {
        let mut byte_offset = 0;
        for ch in run.text.chars() {
            let place = run.places.get(byte_offset).copied().flatten();
            let source_offset = place.and_then(|place| offset_by_place.get(&place).copied());
            cells.push(Cell { ch, kind: run.kind, place, source_offset });
            byte_offset += ch.len_utf8();
        }
    }
    cells
}

/// Marks each code span in `cells`, the text of `block`, as code, if `block` is a part of an HTML block.
/// GFM reads no code span in an HTML block, but Doxygen 1.18.0 does, such as in a cell that mentions a command.
/// As in GFM, only a run of backticks of the same length closes a code span.
fn mask_code_spans(block: &Block, cells: &mut [Cell]) {
    if block.syntax == Syntax::CommonMark {
        return;
    }
    // A backtick on another line can belong to the body of a verbatim block.
    for line in cells.split_mut(|cell| cell.kind.is_break()) {
        let mut pos = 0;
        while let Some(opener) = next_backtick_run(line, pos) {
            pos = opener.end;
            let mut closer = next_backtick_run(line, opener.end);
            while let Some(run) = closer.clone().filter(|run| run.len() != opener.len()) {
                closer = next_backtick_run(line, run.end);
            }
            if let Some(closer) = closer {
                pos = closer.end;
                line[opener.end..closer.start].iter_mut().for_each(|cell| cell.kind = Kind::Masked);
                line[opener].iter_mut().for_each(|cell| cell.kind = Kind::Dropped);
                line[closer].iter_mut().for_each(|cell| cell.kind = Kind::Dropped);
            }
        }
    }
}

/// Returns the first run of backticks in the prose of `cells` from the cell `start` on.
fn next_backtick_run(cells: &[Cell], start: usize) -> Option<Range<usize>> {
    let is_backtick = |cell: &Cell| cell.kind == Kind::Prose && cell.ch == '`';
    let run_start = start + cells[start..].iter().position(is_backtick)?;
    let run_len = cells[run_start..].iter().take_while(|cell| is_backtick(cell)).count();
    Some(run_start..run_start + run_len)
}

#[cfg(test)]
mod tests;
