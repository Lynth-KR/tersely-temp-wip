// SPDX-License-Identifier: MIT
//! This module splits the text of a Doxygen comment into verbatim blocks and the stretches outside them.
//! The body of a verbatim block, such as that of `\code`, is not Markdown.
//! The Markdown grammar reads each stretch.
//!
//! The grammar knows no command, so the body of a verbatim block can change how the grammar reads the text around it.
//! So this module finds the commands in the blocks of the grammar, edits the text, and parses it again.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use crate::parse::ir::blocks::{Block, Kind, Syntax};
use crate::parse::ir::map::Place;
use crate::parse::markdown::Source;
use crate::parse::markdown::gfm::{self, OutputUpToLimit};
use crate::parse::nesting::NestingOverflow;
use crate::text::position::LineNumber;

use super::commands::{Class, info};
use super::lines::{Text, content_of};
use super::parser::{Cell, Lexer, Token};
use super::{CommandRole, ProjectTags, cells_of, mask_code_spans, resolve_role};

/// This enum is a segment of the text of a comment.
pub(super) enum CommentSegment {
    /// This segment is a stretch that the Markdown grammar reads, as `markdown_stretch` returns it.
    /// `code_line_numbers` contains the lines that belong only to a verbatim block that the stretch masks.
    /// `inline_code_ranges` contains the bytes of the text on each masked line of a link or a formula in a sentence.
    Markdown { stretch: Source, code_line_numbers: Vec<LineNumber>, inline_code_ranges: Vec<Range<usize>> },
    /// This segment is a verbatim block, with its begin and its end command.
    VerbatimBlock(Range<usize>),
}

/// This struct is an edit of the comment text that the Markdown grammar needs, because the grammar knows no command.
struct StretchEdit {
    /// This is the range of bytes of the text that `replacement` replaces.
    range: Range<usize>,
    replacement: Source,
    /// If the edit masks a link or a formula in a sentence, this contains the bytes of the text on each of its lines.
    inline_code_ranges: Vec<Range<usize>>,
}

impl StretchEdit {
    /// Returns the edit that writes a blank line before the line of a command that ends a table.
    /// `prefix` contains what precedes the command on its line.
    /// It contains only blanks and the `>` of each block quote, because a table row starts after them.
    fn blank_line(source: &Source, prefix: Range<usize>) -> Self {
        // A blank line without the `>` ends the block quote and each list inside it.
        // A line feed after a line that ends with only a carriage return belongs to that line ending.
        // So the blank line ends as the line before it does.
        let text = [&source.text[prefix.clone()], &source.text[prefix.start - 1..prefix.start]].concat();
        let places = vec![None; text.len()];
        Self { range: prefix.start..prefix.start, replacement: Source { text, places }, inline_code_ranges: Vec::new() }
    }

    /// Returns the edit that masks the text on each line of `verbatim_block`.
    /// GFM ends a paragraph and most HTML at a blank line, so each masked line contains one character.
    /// GFM can also end them at a line outside their containers.
    /// So each line after the first starts with the markers of the containers.
    fn masked_block(text: &Text, verbatim_block: VerbatimBlock) -> Self {
        let VerbatimBlock { range, is_inline, container_prefix, .. } = verbatim_block;
        let mut replacement = Source::default();
        let mut inline_code_ranges = Vec::new();
        let mut line_start = range.start;
        let first_line_index = text.source.text[..line_start].matches('\n').count();
        let lines = text.source.text[range.clone()].split('\n');
        for (line, (&number, lead)) in lines.zip(text.leads.iter().skip(first_line_index)) {
            let line_end = line_start + line.len();
            let content_start = if line_start == range.start {
                line_start
            } else {
                replacement.text.push('\n');
                replacement.text.push_str(&container_prefix);
                replacement.places.resize(replacement.text.len(), None);
                line_end - content_of(line, &container_prefix).len()
            };
            // On a blank line, `content_start` is the end of the line, which has no place.
            // So the place of the line is where the lexer of Clang starts it.
            let place = if content_start == line_end {
                Some(Place { line: number, offset: lead.offset })
            } else {
                text.source.place(content_start)
            };
            replacement.text.push(char::REPLACEMENT_CHARACTER);
            replacement.places.resize(replacement.text.len(), place);
            if is_inline {
                inline_code_ranges
                    .push(content_start..content_start + text.source.text[content_start..line_end].trim_end().len());
            }
            line_start = line_end + 1;
        }
        Self { range, replacement, inline_code_ranges }
    }

    /// Returns the lines of the replacement between its first and its last line.
    /// The text around a verbatim block can share only those two lines with the block.
    /// The result is empty for a link or a formula in a sentence, because its lines are lines of the paragraph.
    fn code_line_numbers(&self) -> impl Iterator<Item = LineNumber> {
        let mut numbers = self.replacement.places.iter().flatten().map(|place| place.line);
        let first_number = numbers.clone().next();
        let last_number = numbers.next_back();
        let is_inline = !self.inline_code_ranges.is_empty();
        numbers.filter(move |&number| !is_inline && Some(number) != first_number && Some(number) != last_number)
    }
}

/// This struct is a verbatim block whose begin command the Markdown grammar leaves in the text.
struct VerbatimBlock {
    /// This is the range of bytes of the text from the begin command to the end command, with both commands.
    /// Without an end command, the block ends with the comment, as in Clang.
    range: Range<usize>,
    is_closed: bool,
    /// This is true for a closed link or formula that is a part of the sentence around it.
    is_inline: bool,
    /// Each masked line after the first starts with this text, so that it stays in the containers of the block.
    container_prefix: String,
}

/// Returns the bytes `range` of `source` with `edits`, which are in the order of the text.
fn markdown_stretch(source: &Source, range: Range<usize>, edits: &[StretchEdit]) -> Source {
    let mut stretch = Source::default();
    let mut pos = range.start;
    let mut append = |text: &str, places: &[Option<Place>]| {
        stretch.text.push_str(text);
        stretch.places.extend_from_slice(places);
    };
    for StretchEdit { range: edit_range, replacement, .. } in edits {
        if (pos..range.end).contains(&edit_range.start) {
            append(&source.text[pos..edit_range.start], &source.places[pos..edit_range.start]);
            append(&replacement.text, &replacement.places);
            pos = edit_range.end;
        }
    }
    append(&source.text[pos..range.end], &source.places[pos..range.end]);
    stretch
}

/// Splits the text of a comment into the stretches that the Markdown grammar reads and the verbatim blocks.
/// A verbatim block starts at a begin command that the Markdown grammar leaves in the text, outside code.
/// It ends after the end command that `verbatim_block_end` finds, or at the end of the comment.
/// If a stretch nests past the limit, this function returns the opener of its first level past the limit.
/// The body of a verbatim block is not Markdown, so no level in it counts.
///
/// GFM ends a table at a blank line or at the start of another block, and it knows no command.
/// So this function writes a blank line before a table row whose command ends the table.
/// A blank line preserves the list or the block quote around the table, unlike a new stretch.
///
/// If the stretch lacks the start tag of a `<table>`, the Markdown grammar reads the cells of the table as prose.
/// So no new stretch starts after a verbatim block in such a table, and the stretch around the block masks its text.
pub(super) fn split_segments(
    text: &Text,
    offset_by_place: &BTreeMap<Place, usize>,
    aliases: &ProjectTags,
) -> Result<Vec<CommentSegment>, NestingOverflow> {
    let source = &text.source;
    let mut segments = Vec::new();
    let mut edits: Vec<StretchEdit> = Vec::new();
    // These are the starts of the verbatim blocks that the stretch masks or masked in an earlier iteration.
    // A stretch masks each block at most once.
    // Without this limit, masks can reveal and hide each other in exponentially many iterations of the loop.
    let mut masked_starts = BTreeSet::new();
    let mut pos = 0;
    while pos < source.text.len() {
        let OutputUpToLimit { output, overflow, table_body_row_starts, hidden_blocks } =
            gfm::blocks_up_to_limit(&markdown_stretch(source, pos..source.text.len(), &edits));
        let visible_verbatim_block = (output.blocks.iter())
            .filter_map(|block| {
                let mut verbatim_blocks = verbatim_blocks(block, &source.text, offset_by_place, aliases);
                // A later edit can remove a mask, and the stretch masks each block only once.
                // So a link or a formula that lost its mask ends the stretch.
                // Otherwise the Markdown grammar reads its body as prose.
                verbatim_blocks.find(|verbatim_block| {
                    !verbatim_block.is_inline || masked_starts.contains(&verbatim_block.range.start)
                })
            })
            .min_by_key(|block| block.range.start);
        let stretch_end = visible_verbatim_block.as_ref().map_or(source.text.len(), |block| block.range.start);
        let visible_html_mask_index = first_visible_html_mask_index(&edits, &output.blocks)
            .filter(|&index| edits[index].range.start < stretch_end);
        // A mask that this iteration adds before the visible mask can hide that mask.
        let search_end = visible_html_mask_index.map_or(stretch_end, |index| edits[index].range.start);
        // The stretch masks a block in HTML that is not prose, and a link or a formula in a sentence.
        let mut blocks_to_mask: Vec<VerbatimBlock> = Vec::new();
        for (blocks, are_hidden) in [(&output.blocks, false), (&hidden_blocks, true)] {
            for block in blocks {
                // Without an end command, a mask hides the prose after the HTML.
                let maskable_blocks = verbatim_blocks(block, &source.text, offset_by_place, aliases)
                    .filter(|verbatim_block| verbatim_block.is_inline || (are_hidden && verbatim_block.is_closed))
                    .filter(|verbatim_block| {
                        verbatim_block.range.start < search_end && !masked_starts.contains(&verbatim_block.range.start)
                    });
                // In a paragraph, a character of the body, such as a backtick, can pair with one after the body.
                // So the later commands of the paragraph are certain only after a mask replaces the body.
                let max_count = if block.syntax == Syntax::CommonMark { 1 } else { usize::MAX };
                blocks_to_mask.extend(maskable_blocks.take(max_count));
            }
        }
        blocks_to_mask.sort_by_key(|block| block.range.start);
        let first_verbatim_start = blocks_to_mask.first().map_or(search_end, |block| block.range.start);
        // A `\code` in a row is a command only after its table ends.
        // So the check of the rows precedes the check of the overflow.
        let command_prefix = table_body_row_starts
            .iter()
            .filter_map(|place| offset_by_place.get(place).copied())
            // A line in the body of a block in `blocks_to_mask` can be a row only until a mask replaces the body.
            .take_while(|&row_start| row_start < first_verbatim_start)
            .map(|row_start| {
                // CommonMark also ends a line at a carriage return without a line feed.
                source.text[..row_start].rfind(['\n', '\r']).map_or(0, |line_ending| line_ending + 1)..row_start
            })
            // A masked line is not a command, and a second blank line changes nothing.
            .filter(|prefix| !edits.iter().any(|edit| (edit.range.start..=edit.range.end).contains(&prefix.start)))
            .find(|prefix| ends_table(source, prefix.end, aliases));
        if let Some(prefix) = command_prefix {
            insert_edit(&mut edits, StretchEdit::blank_line(source, prefix));
            continue;
        }
        if !blocks_to_mask.is_empty() {
            for block in blocks_to_mask {
                // The begin command of a block can be in the body of the block before it.
                if !edits.iter().any(|edit| edit.range.contains(&block.range.start)) {
                    masked_starts.insert(block.range.start);
                    insert_edit(&mut edits, StretchEdit::masked_block(text, block));
                }
            }
            continue;
        }
        if let Some(index) = visible_html_mask_index {
            // The HTML with the begin command does not contain the whole block.
            // For example, the HTML in a heading ends with the line of the begin command.
            edits.remove(index);
            continue;
        }
        if let Some(overflow) = overflow {
            // If a verbatim block starts before the opener past the limit, the opener can be in its body.
            // The next iteration of the loop and `read_text` count the levels outside the body again.
            let opener_offset = overflow.place.and_then(|place| offset_by_place.get(&place).copied());
            let block_start = visible_verbatim_block.as_ref().map(|block| block.range.start);
            if block_start.zip(opener_offset).is_none_or(|(start, opener)| start > opener) {
                return Err(overflow);
            }
        }
        if pos < stretch_end {
            let stretch_edits = || edits.iter().take_while(|edit| edit.range.start < stretch_end);
            segments.push(CommentSegment::Markdown {
                stretch: markdown_stretch(source, pos..stretch_end, &edits),
                code_line_numbers: stretch_edits().flat_map(StretchEdit::code_line_numbers).collect(),
                inline_code_ranges: stretch_edits().flat_map(|edit| edit.inline_code_ranges.clone()).collect(),
            });
        }
        let Some(verbatim_block) = visible_verbatim_block else { break };
        pos = verbatim_block.range.end;
        segments.push(CommentSegment::VerbatimBlock(verbatim_block.range));
        // An earlier iteration can have added an edit after `pos`, and the next stretch can read that text differently.
        edits.clear();
        masked_starts.clear();
    }
    Ok(segments)
}

/// Returns the index of the first mask in `edits` of a block in HTML whose text is in `blocks`.
/// `blocks` contains the prose of the edited text.
fn first_visible_html_mask_index(edits: &[StretchEdit], blocks: &[Block]) -> Option<usize> {
    let mut mask_places: Vec<Place> = Vec::new();
    for run in blocks.iter().flat_map(|block| &block.runs) {
        for (offset, _) in run.text.match_indices(char::REPLACEMENT_CHARACTER) {
            mask_places.extend(run.places.get(offset).copied().flatten());
        }
    }
    // A replacement character that the author wrote has a place outside each edit.
    edits.iter().position(|edit| {
        edit.inline_code_ranges.is_empty()
            && mask_places.iter().any(|&place| edit.replacement.places.contains(&Some(place)))
    })
}

/// Inserts `edit` into `edits`, which are in the order of the text and do not overlap.
/// An edit changes how Markdown reads the text after it, so the rows after it can be different rows.
/// So this function removes each blank line after `edit`, and each mask that starts in the range of `edit`.
fn insert_edit(edits: &mut Vec<StretchEdit>, edit: StretchEdit) {
    edits.retain(|other| {
        let is_mask = !other.range.is_empty();
        other.range.start < edit.range.start || (is_mask && other.range.start >= edit.range.end)
    });
    edits.insert(edits.partition_point(|other| other.range.start < edit.range.start), edit);
}

/// Reports whether the verbatim block of the command `name` is a part of the sentence around it.
/// Clang ends the paragraph at each verbatim block.
/// Doxygen 1.18.0 reads a link and an inline formula in a sentence.
fn is_sentence_part(name: &str) -> bool {
    matches!(name, "link" | "f$" | "f(")
}

/// Reports whether a line of `verbatim_text` is blank, where `container_prefix` leads each line after the first.
/// A blank line ends the sentence.
fn contains_blank_line(verbatim_text: &str, container_prefix: &str) -> bool {
    verbatim_text.split('\n').any(|line| content_of(line, container_prefix).trim_end().is_empty())
}

/// Reports whether the table row at the byte `row_start` starts with a command that ends the table.
fn ends_table(source: &Source, row_start: usize, aliases: &ProjectTags) -> bool {
    let row = source.text[row_start..].lines().next().unwrap_or_default();
    let mut cells: Vec<Cell> = row
        .char_indices()
        .map(|(offset, ch)| {
            let source_offset = row_start + offset;
            Cell { ch, kind: Kind::Prose, place: source.place(source_offset), source_offset: Some(source_offset) }
        })
        .collect();
    let tokens = Lexer { cells: &mut cells, text: &source.text }.tokens(|name| resolve_role(aliases, name).is_some());
    let Some(Token::Command { name, .. }) = tokens.first() else { return false };
    // A cell can start with a link or an inline formula.
    let can_start_cell = name == "subpage" || is_sentence_part(name);
    // A condition selects lines, so the lines after it can be more rows of the table.
    let is_condition = matches!(name.as_str(), "if" | "ifnot" | "else" | "elseif" | "endif" | "cond" | "endcond");
    let opens_block = matches!(info(name).map(|command| command.class), Some(Class::VerbatimBlock { .. }))
        || matches!(resolve_role(aliases, name), Some(CommandRole::VerbatimLine(_) | CommandRole::Block(_)));
    opens_block && !can_start_cell && !is_condition
}

/// Returns the byte after the end command of the verbatim block whose begin command ends at the byte `name_end`.
/// The begin command consists of `command_marker` and `name`, and `end_name` is the name of the end command in Clang.
fn verbatim_block_end(text: &str, name_end: usize, command_marker: char, name: &str, end_name: &str) -> Option<usize> {
    let command_end = |command: &str| text[name_end..].find(command).map(|offset| name_end + offset + command.len());
    let clang_end = command_end(&format!("{command_marker}{end_name}"));
    if name != "link" {
        return clang_end;
    }
    // Clang ends `\link` only at `\/link`, so with `\endlink` its block hides the rest of the comment.
    // But Doxygen 1.18.0 ends `\link` at `\endlink` or `@endlink`, whatever the marker of the begin command.
    [clang_end, command_end("\\endlink"), command_end("@endlink")].into_iter().flatten().min()
}

/// Returns the text that starts each masked line of `block` after the first, such as `  > ` after `- > `.
/// Each `>` and each tab of the markers stays, and a blank replaces each other character.
/// `text` is the text of the comment.
fn container_prefix_of(block: &Block, text: &str, offset_by_place: &BTreeMap<Place, usize>) -> String {
    let markers = block.lead.content_starts.first_key_value().and_then(|(&number, &content_start)| {
        let text_offset_of = |start| offset_by_place.get(&Place::new(number, start)).copied();
        text.get(text_offset_of(block.lead.start)?..text_offset_of(content_start)?)
    });
    let markers = markers.unwrap_or_default();
    // A blank in place of a tab can have fewer columns, so a masked line can end the list item that contains it.
    markers.chars().map(|ch| if matches!(ch, '>' | '\t') { ch } else { ' ' }).collect()
}

/// Returns the verbatim block of each begin command in `block`, in the order of the text.
/// The text of a verbatim line command contains no command, as `lexVerbatimLineText` of Clang reads it.
fn verbatim_blocks<'a>(
    block: &'a Block,
    text: &'a str,
    offset_by_place: &BTreeMap<Place, usize>,
    aliases: &'a ProjectTags,
) -> impl Iterator<Item = VerbatimBlock> + use<'a> {
    let cells = cells_of(block, offset_by_place);
    let container_prefix = container_prefix_of(block, text, offset_by_place);
    let mut rest_start = 0;
    // Each search starts again after the block before it.
    // A quotation mark or a backtick in the body of that block pairs with none after the body.
    std::iter::from_fn(move || {
        let mut rest = cells[rest_start..].to_vec();
        mask_code_spans(block, &mut rest);
        let tokens = Lexer { cells: &mut rest, text }.tokens(|name| resolve_role(aliases, name).is_some());
        let mut skips_line = false;
        for token in &tokens {
            match token {
                Token::Break { .. } => skips_line = false,
                Token::Command { range, name } if !skips_line => {
                    let (first_cell, last_cell) = (rest[range.start], rest[range.end - 1]);
                    if let Some(Class::VerbatimBlock { end: end_name }) = info(name).map(|command| command.class)
                        && let (Some(start), Some(last_offset)) = (first_cell.source_offset, last_cell.source_offset)
                    {
                        let name_end = last_offset + last_cell.ch.len_utf8();
                        let closed_end = verbatim_block_end(text, name_end, first_cell.ch, name, end_name);
                        // Hidden text without an end command contains no block, so a later command can open one.
                        let resume_offset = closed_end.unwrap_or(name_end);
                        let is_in_rest = |cell: &Cell| cell.source_offset.is_some_and(|offset| offset >= resume_offset);
                        rest_start += rest.iter().position(is_in_rest).unwrap_or(rest.len());
                        return Some(VerbatimBlock {
                            range: start..closed_end.unwrap_or(text.len()),
                            is_closed: closed_end.is_some(),
                            is_inline: is_sentence_part(name)
                                && closed_end
                                    .is_some_and(|end| !contains_blank_line(&text[start..end], &container_prefix)),
                            container_prefix: container_prefix.clone(),
                        });
                    }
                    skips_line = matches!(resolve_role(aliases, name), Some(CommandRole::VerbatimLine(_)));
                }
                Token::Text { .. } | Token::Command { .. } | Token::Unknown { .. } | Token::Html { .. } => {}
            }
        }
        rest_start = cells.len();
        None
    })
}
