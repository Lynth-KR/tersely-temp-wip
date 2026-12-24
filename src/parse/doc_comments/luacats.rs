// SPDX-License-Identifier: MIT
//! This module is the reader of the doc comments of Lua that the annotations of `LuaLS` define.
//!
//! It reads each `---` line as `buildLuaDoc` of `LuaLS` 3.19.4 does.
//! A line with the head and the name of an annotation passes to the ported parser.
//! The ported parser returns the bytes that the annotation consumes on each line.
//! The rest of such a line is its tail, and every other line is a description.
//! `comrak` reads the descriptions between two annotations as one Markdown text.
//! It reads each tail as a text of its own, and each block of a tail becomes a paragraph.
//!
//! The wiki of `LuaLS` decides which part is prose.
//! Its list of annotations states the syntax of each as values, and it describes no other annotation.
//! So the values are not prose, and a line with an unknown name is a description.
//! The wiki names a description after the values of `@param`, `@field` and `@alias`, and a comment after `@return`.
//! It names `# description` after each value of `@alias`.
//! It says nothing of the tail of the other annotations, so that tail is prose too.
//! The page of `@see` names a symbol and no description after it, but its tail is prose too.
//! The path of `@source` is a value, and the case `source` of `docSwitch` consumes the whole rest of the line.
//! The wiki lists the Markdown of a description.
//! The list names links with their `lua://` destinations, images, emphasis and `<br>`.
//! The list names no table, and every other HTML tag is HTML of Markdown.
//!
//! The text below, from `luacats/README.md`, states the places of prose that the reader extracts and how it reads them.
#![doc = include_str!("luacats/README.md")]

mod parser;

use std::ops::Range;

use super::{MatchCase, ProjectTags, TagList};
use crate::parse::extract::{Comment, CommentLineOffset, Line, comment_line_range};
use crate::parse::ir::blocks::{Block, Kind, ReaderOutput, Run};
use crate::parse::ir::map::Scope;
use crate::parse::markdown::{Source, gfm, html};
use crate::parse::nesting::{self, NestingOverflow};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ProjectTagRole {
    Prose,
    Code,
    Nothing,
}

fn project_tag_role(tags: &ProjectTags, name: &str) -> Option<ProjectTagRole> {
    tags.list_of(name, MatchCase::Exact).map(|list| match list {
        TagList::Prose => ProjectTagRole::Prose,
        TagList::Code => ProjectTagRole::Code,
        TagList::Ignore => ProjectTagRole::Nothing,
    })
}

/// Reports whether `LuaLS` reads the annotation `name`.
/// A tag of the project with such a name is an error of the configuration.
pub(crate) fn reads(name: &str) -> bool {
    parser::NAMES.contains(&name)
}

/// Reports whether `name` has the form of the name of an annotation without its `@`.
/// That form is one name token of `Parser`.
pub(crate) fn is_tag_name(name: &str) -> bool {
    parser::is_name(name)
}

/// This is the Markdown of a description and of a tail.
/// That Markdown uses the extensions of the spec of GFM.
/// A block of raw HTML passes as written, so the shared HTML grammar decodes no reference in it.
const MARKDOWN: gfm::Format = gfm::Format {
    extensions: gfm::ExtensionSet::Spec,
    reads_alerts: false,
    elements: html::HTML,
    decodes: gfm::decodes_nothing,
    names: None,
};

/// This enum represents one text segment of a comment, in the order of the source.
enum CommentPart {
    /// This variant contains the description lines between two annotation lines.
    /// Markdown reads those description lines as blocks.
    Description(Source),
    /// This variant contains the tail of an annotation.
    /// Each Markdown block of the tail becomes a paragraph without list relations.
    Tail(Source),
    /// This variant contains the rest of the line of a tag of `code-tags`.
    Code(Source),
}

/// Returns the blocks of the doc comment `comment` of Lua, a run of `---` lines or a long comment with an annotation.
/// A text that nests more than 100 levels of lists or block quotes produces a finding and no block.
pub(crate) fn read(comment: &Comment, tags: &ProjectTags) -> ReaderOutput {
    let is_long_comment = comment.form.is_block();
    let parts = if is_long_comment { long_parts(comment, tags) } else { line_parts(comment, tags) };
    blocks_of_parts(parts)
        .unwrap_or_else(|overflow| nesting::comment_output(&comment.lines, overflow, "block quotes or lists"))
}

/// Returns the blocks of `parts`, or the opener of the first level past the limit of nesting.
fn blocks_of_parts(parts: Vec<CommentPart>) -> Result<ReaderOutput, NestingOverflow> {
    let mut output = ReaderOutput::default();
    for part in parts {
        match part {
            CommentPart::Description(text) => output.append(gfm::blocks_of(&text, MARKDOWN)?),
            CommentPart::Tail(text) => {
                // A tail starts on the line of its annotation, so each block is a paragraph and no list contains it.
                let mut tail_output = gfm::blocks_of(&text, MARKDOWN)?;
                for block in &mut tail_output.blocks {
                    block.scope = Scope::Paragraph;
                }
                tail_output.lists.clear();
                output.append(tail_output);
            }
            CommentPart::Code(text) => {
                // A code block alone produces no unit.
                let runs = vec![Run::new(Kind::Masked, text.text, text.places)];
                output.blocks.push(Block::of_runs(Scope::Paragraph, runs));
            }
        }
    }
    Ok(output)
}

/// Adds the bytes `range` of `line` to `target`, each with its place.
fn copy_line_range(line: &Line, range: &Range<CommentLineOffset>, target: &mut Source) {
    target.places.extend(line.places_in(range));
    target.text.push_str(line.text_in(range));
}

/// When `target` already contains text, this function adds a line feed with no place to `target`.
fn push_newline(target: &mut Source) {
    if !target.text.is_empty() {
        target.text.push('\n');
        target.places.push(None);
    }
}

/// Returns the byte length of the blanks that open `text`.
fn leading_blank_len(text: &str) -> usize {
    text.len() - text.trim_start_matches([' ', '\t']).len()
}

/// Returns the trimmed tail source of `line` from the byte `from`, or `None` when the tail contains no text.
fn tail_source(line: &Line, from: CommentLineOffset) -> Option<Source> {
    let mut source = Source::default();
    let end = CommentLineOffset::new(line.text_with_syntax.trim_end().len()).max(from);
    copy_line_range(line, &(from..end), &mut source);
    (!source.text.is_empty()).then_some(source)
}

fn project_tag_part(line: &Line, name_end: CommentLineOffset, role: ProjectTagRole) -> Option<CommentPart> {
    let from = name_end + leading_blank_len(line.text_from(name_end));
    match role {
        ProjectTagRole::Prose => tail_source(line, from).map(CommentPart::Tail),
        ProjectTagRole::Code => tail_source(line, from).map(CommentPart::Code),
        ProjectTagRole::Nothing => None,
    }
}

/// When the description lines of `description` contain non-blank text, this function moves them to `parts`.
fn flush_description(description: &mut Source, parts: &mut Vec<CommentPart>) {
    let text = std::mem::take(description);
    if !text.text.trim().is_empty() {
        parts.push(CommentPart::Description(text));
    }
}

/// Returns the parts of a run of `---` lines.
fn line_parts(comment: &Comment, tags: &ProjectTags) -> Vec<CommentPart> {
    let lines = &comment.lines;
    let raw_lines: Vec<&str> = lines.iter().map(|line| line.text_with_syntax.as_str()).collect();
    let mut parts = Vec::new();
    let mut description = Source::default();
    let mut line_index = 0;
    while line_index < raw_lines.len() {
        let text = raw_lines[line_index];
        if let Some(name_range) = parser::head(text).and_then(|after| parser::name(text, after)) {
            let tag = &text[name_range.clone()];
            if let Some(role) = project_tag_role(tags, tag) {
                flush_description(&mut description, &mut parts);
                parts.extend(project_tag_part(&lines[line_index], CommentLineOffset::new(name_range.end), role));
                line_index += 1;
                continue;
            }
            if let Some(extent) =
                reads(tag).then(|| parser::parse(&raw_lines, line_index, name_range.end, tag)).flatten()
            {
                flush_description(&mut description, &mut parts);
                for index in line_index..extent.next_line_index {
                    if extent.description_lines.contains(&index) {
                        push_newline(&mut description);
                        copy_line_range(
                            &lines[index],
                            &lines[index].range_from(CommentLineOffset::new(3)),
                            &mut description,
                        );
                        continue;
                    }
                    flush_description(&mut description, &mut parts);
                    let parse_end = extent.line_ends.get(&index).copied().unwrap_or(raw_lines[index].len());
                    let tail_start = match extent.value_ends.get(&index) {
                        Some(Some(value_end)) => parser::value_tail_start(raw_lines[index], *value_end),
                        // `value_tail_start` scans from `end + 1`, so subtracting 1 avoids skipping the first byte.
                        Some(None) => parser::value_tail_start(raw_lines[index], parse_end.saturating_sub(1)),
                        // `buildLuaDoc` starts the tail at the finish that the case returns.
                        // That finish can precede the end of the parse.
                        // The case `class` leaves its generics before that finish, and the case `meta` leaves its name.
                        // The wiki defines them as values ("@class", "@meta"), so the tail starts where the parse ends.
                        None => parser::tail_start(raw_lines[index], parse_end),
                    };
                    parts.extend(tail_source(&lines[index], CommentLineOffset::new(tail_start)).map(CommentPart::Tail));
                }
                flush_description(&mut description, &mut parts);
                line_index = extent.next_line_index;
                continue;
            }
        }
        push_newline(&mut description);
        copy_line_range(&lines[line_index], &lines[line_index].range_from(CommentLineOffset::new(3)), &mut description);
        line_index += 1;
    }
    flush_description(&mut description, &mut parts);
    parts
}

/// Returns the parts of a long comment whose text starts with `@`.
/// The comment opener and the closing bracket are not text.
/// The tokens of the annotation stop at the end of the line of the `@`, and the rest of the comment is the tail.
/// The wiki writes `@as` only in such a comment.
fn long_parts(comment: &Comment, tags: &ProjectTags) -> Vec<CommentPart> {
    let lines = &comment.lines;
    let comment_closer = match comment.form {
        crate::parse::extract::CommentForm::Block(kind) => kind.closer(),
        crate::parse::extract::CommentForm::Line(_) | crate::parse::extract::CommentForm::Docstring(_) => {
            std::borrow::Cow::Borrowed("")
        }
    };
    let opener_len = comment.syntax_opener().len();
    let last_line_index = lines.len().saturating_sub(1);
    let content_ranges: Vec<Range<CommentLineOffset>> = lines
        .iter()
        .enumerate()
        .map(|(index, line)| {
            let start = if index == 0 { opener_len.min(line.text_with_syntax.len()) } else { 0 };
            let end = if index == last_line_index {
                line.text_with_syntax
                    .strip_suffix(comment_closer.as_ref())
                    .map_or(line.text_with_syntax.len(), str::len)
            } else {
                line.text_with_syntax.len()
            };
            comment_line_range(start..end.max(start))
        })
        .collect();
    let text_from = |start_line_index: usize, from: CommentLineOffset| {
        let mut source = Source::default();
        for (index, line) in lines.iter().enumerate().skip(start_line_index) {
            if index > start_line_index {
                push_newline(&mut source);
            }
            let start = if index == start_line_index { from } else { content_ranges[index].start };
            copy_line_range(line, &(start..content_ranges[index].end.max(start)), &mut source);
        }
        source
    };
    let first_non_blank = lines.iter().zip(&content_ranges).enumerate().find_map(|(index, (line, range))| {
        let text = line.text_in(range);
        let blank_len = text.len() - text.trim_start().len();
        (blank_len < text.len()).then_some((index, range.start + blank_len))
    });
    let annotation_parts = first_non_blank.and_then(|(line_index, offset)| {
        let text = lines[line_index].text_in(&(CommentLineOffset::ZERO..content_ranges[line_index].end));
        if !text[offset.get()..].starts_with('@') {
            return None;
        }
        let name_range = parser::name(text, offset.get() + 1)?;
        let tag = &text[name_range.clone()];
        if let Some(role) = project_tag_role(tags, tag) {
            let from = name_range.end + leading_blank_len(&text[name_range.end..]);
            let mut rest = text_from(line_index, CommentLineOffset::new(from));
            let trimmed_len = rest.text.trim_end().len();
            rest.text.truncate(trimmed_len);
            rest.places.truncate(trimmed_len);
            let part = match role {
                ProjectTagRole::Prose if !rest.text.is_empty() => Some(CommentPart::Tail(rest)),
                ProjectTagRole::Code if !rest.text.is_empty() => Some(CommentPart::Code(rest)),
                ProjectTagRole::Prose | ProjectTagRole::Code | ProjectTagRole::Nothing => None,
            };
            return Some(part.into_iter().collect());
        }
        let extent = reads(tag).then(|| parser::parse(&[text], 0, name_range.end, tag)).flatten()?;
        // The case `source` consumes the whole rest of the comment as the path.
        if tag == "source" {
            return Some(Vec::new());
        }
        let parse_end = extent.line_ends.get(&0).copied().unwrap_or(text.len());
        let rest = text_from(line_index, CommentLineOffset::new(parser::tail_start(text, parse_end)));
        Some(if rest.text.trim().is_empty() { Vec::new() } else { vec![CommentPart::Tail(rest)] })
    });
    annotation_parts.unwrap_or_else(|| {
        let text = text_from(0, content_ranges.first().map_or(CommentLineOffset::ZERO, |range| range.start));
        if text.text.trim().is_empty() { Vec::new() } else { vec![CommentPart::Description(text)] }
    })
}

#[cfg(test)]
mod tests;
