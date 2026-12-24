// SPDX-License-Identifier: MIT
//! This module is the reader of comment-based help of PowerShell.
//!
//! The extraction marks the comments that are help (`extract/powershell.rs`).
//! It uses the functions of `HelpCommentsParser.cs` in PowerShell v7.7.1 that `help_comments_parser` ports.
//! This reader uses those functions too.
//! The reader accepts the lines of the comments of one help block, and maps the section of each keyword.
//!
//! The text below, from `pshelp/README.md`, states the places of prose that the reader extracts and how it reads them.
#![doc = include_str!("pshelp/README.md")]

#[cfg(test)]
mod tests;

use crate::parse::extract::Comment;
use crate::parse::ir::blocks::{Block, Kind, ReaderOutput, Run, Skip};
use crate::parse::ir::map::Scope;
use crate::text::position::LineNumber;

use crate::parse::extract::powershell::help_comments_parser::{
    Keyword, SectionLine, TextLine, Token, TokenKind, analyze_comment_block, block_lines, get_example_sections,
    get_section,
};

/// This enum names what a section of one keyword becomes.
enum SectionRole {
    /// The page defines no markup in a section, so a star, a dash, a backtick or a `<` stays prose.
    Prose,
    /// The content contains a value, code or a name, so it produces no block.
    /// The page assigns `.INPUTS` and `.OUTPUTS` a type and an optional description, and it names no end of the type.
    /// So no text says which part is prose.
    NoBlock,
    /// The code and the output of an example appear first, and the remarks after them are prose.
    /// The page assigns `.EXAMPLE` a command, optional output and an optional description, and it names no split.
    /// So `GetExampleSections` splits them.
    Example,
}

fn section_role(keyword: Keyword) -> SectionRole {
    match keyword {
        Keyword::Synopsis | Keyword::Description | Keyword::Notes | Keyword::Parameter => SectionRole::Prose,
        Keyword::Example => SectionRole::Example,
        Keyword::Inputs
        | Keyword::Outputs
        | Keyword::Link
        | Keyword::Component
        | Keyword::Role
        | Keyword::Functionality
        | Keyword::ForwardHelpTargetName
        | Keyword::ForwardHelpCategory
        | Keyword::RemoteHelpRunspace
        | Keyword::ExternalHelp => SectionRole::NoBlock,
    }
}

/// Returns the blocks of the comments `group`, which are one help block or the comment before one parameter.
/// The comments follow each other on consecutive lines.
pub(crate) fn read(group: &[&Comment]) -> ReaderOutput {
    // The text of a block comment is the token, and each line of a run of line comments is a token of its own.
    let texts: Vec<String> = group
        .iter()
        .filter(|comment| comment.form.is_block())
        .map(|comment| comment.lines.iter().map(|line| line.text_with_syntax.as_str()).collect::<Vec<_>>().join("\n"))
        .collect();
    let mut block_texts = texts.iter();
    let mut tokens = Vec::new();
    for comment in group {
        if comment.form.is_block() {
            let (Some(first), Some(last), Some(text)) =
                (comment.lines.first(), comment.lines.last(), block_texts.next())
            else {
                continue;
            };
            tokens.push(Token {
                kind: TokenKind::Comment,
                start_line: first.number.get(),
                end_line: last.number.get(),
                column: first.start,
                text,
            });
        } else {
            for line in &comment.lines {
                tokens.push(Token {
                    kind: TokenKind::Comment,
                    start_line: line.number.get(),
                    end_line: line.number.get(),
                    column: line.start,
                    text: &line.text_with_syntax,
                });
            }
        }
    }
    let token_indices: Vec<usize> = (0..tokens.len()).collect();
    let lines = block_lines(&tokens, &token_indices);
    let mut output = ReaderOutput::default();
    if let Some(directives) = analyze_comment_block(&lines) {
        for directive in &directives {
            let Some(section) = &directive.section else {
                continue;
            };
            match section_role(directive.keyword) {
                SectionRole::Prose => push_paragraphs(&mut output, &lines, &section.lines),
                SectionRole::NoBlock => {
                    mark_skipped_lines(&mut output, &lines, &section.lines);
                    for line in &section.lines {
                        let source = &lines[line.index];
                        let text = source.text_from(line.skip);
                        let places: Vec<_> = (0..text.len()).map(|at| Some(source.place_at(line.skip + at))).collect();
                        output.add_value_lines(text, &places);
                    }
                }
                SectionRole::Example => {
                    let text = section.to_text(&lines);
                    let remarks_offset = get_example_sections(&text).remarks.unwrap_or(text.len());
                    // Each line of the section ends with a line feed, so the split is at the start of a line.
                    let mut offset = 0;
                    let (code_lines, remark_lines): (Vec<SectionLine>, Vec<SectionLine>) =
                        section.lines.iter().copied().partition(|line| {
                            let is_before_remarks = offset < remarks_offset;
                            offset += lines[line.index].text_from(line.skip).len() + 1;
                            is_before_remarks
                        });
                    mark_skipped_lines(&mut output, &lines, &code_lines);
                    push_paragraphs(&mut output, &lines, &remark_lines);
                }
            }
        }
    } else {
        // The comment before a parameter ends at its first keyword line.
        let mut line_index: isize = -1;
        let section = get_section(&lines, &mut line_index);
        push_paragraphs(&mut output, &lines, &section.lines);
    }
    output
}

/// Marks the lines of `section` as containing no block.
fn mark_skipped_lines(output: &mut ReaderOutput, lines: &[TextLine], section: &[SectionLine]) {
    for line in section {
        if !lines[line.index].text_from(line.skip).trim().is_empty() {
            output.skips.insert(LineNumber::new(lines[line.index].number), Skip::Code);
        }
    }
}

/// Adds a paragraph for each run of lines of `section` that blank lines separate.
fn push_paragraphs(output: &mut ReaderOutput, lines: &[TextLine], section: &[SectionLine]) {
    let mut paragraph_runs: Vec<Run> = Vec::new();
    let mut end_paragraph = |runs: &mut Vec<Run>| {
        if !runs.is_empty() {
            output.blocks.push(Block::of_runs(Scope::Paragraph, std::mem::take(runs)));
        }
    };
    for line in section {
        let source = &lines[line.index];
        let text = source.text_from(line.skip);
        let content = text.trim();
        if content.is_empty() {
            end_paragraph(&mut paragraph_runs);
            continue;
        }
        let content_start = line.skip + (text.len() - text.trim_start().len());
        let places = (0..content.len()).map(|at| Some(source.place_at(content_start + at))).collect();
        if !paragraph_runs.is_empty() {
            paragraph_runs.push(Run::soft_break());
        }
        paragraph_runs.push(Run::new(Kind::Prose, content.to_string(), places));
    }
    end_paragraph(&mut paragraph_runs);
}
