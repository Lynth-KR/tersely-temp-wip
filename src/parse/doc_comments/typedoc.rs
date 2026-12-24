// SPDX-License-Identifier: MIT AND Apache-2.0
//! This module is the reader of the TypeDoc comments of TypeScript.
//!
//! A grammar of its own reads the margin, the tags and the parts, and `comrak` reads the Markdown of each part.
//! The manual of TypeDoc and the spec of TSDoc name the tags and their kinds.
//! The source of TypeDoc 0.28.20 settles what they do not specify, and each rule names the function that it follows.
//! Where the manual and the source disagree, the reader follows the manual, and a comment of the code says so.
//!
//! The reader works in four steps, as TypeDoc does.
//! `text.rs` strips the margin from the text, and `block_lexer.rs` splits the text into tokens.
//! `parser.rs` groups the tokens into the main description and the block tags.
//! `names.rs` finds the ends of the head of a named tag and of the target of a link.
//! This module passes the content of each part to `comrak`, which reads it as CommonMark with the tables of GFM.
//! An inline tag appears in the Markdown as its label, or as U+FFFC where it is code.
//! The runs of that code replace the character afterwards.
//!
//! The text below, from `typedoc/README.md`, states the places of prose that the reader extracts and how it reads them.
//!
//! This file ports code of TypeDoc (Apache License 2.0), and Tersely changed it.
#![doc = include_str!("typedoc/README.md")]

mod block_lexer;
mod names;
mod parser;
mod text;

use std::collections::BTreeMap;

use super::malformed_finding;
use crate::outcome::diagnostic::Finding;
use crate::parse::extract::Comment;
use crate::parse::ir::blocks::{Block, BlockLead, Kind, ReaderOutput, Run, Skip, mark_literal, push};
use crate::parse::ir::map::{Place, Scope};
use crate::parse::markdown::placeholder::{fill_placeholders, push_placeholder};
use crate::parse::markdown::{Source, gfm, html};
use crate::parse::nesting::{self, NestingOverflow};
use crate::text::position::{ByteInLine, LineNumber};

use super::{MatchCase, ProjectTags, TagList};
use block_lexer::{Cell, Tok};
use parser::{Content, Inline, Parser, Part, Piece, TitleToken, is_default};
use text::{Body, is_space};

/// Reports whether TypeDoc reads `name` as a block, inline or modifier tag of its own.
/// A tag of the project with such a name is an error of the configuration.
pub(crate) fn reads(name: &str) -> bool {
    let tag = format!("@{name}");
    [parser::BLOCK_TAGS, parser::INLINE_TAGS, parser::MODIFIER_TAGS].iter().any(|tags| tags.contains(&tag.as_str()))
}

/// This enum represents how the project classifies a tag that TypeDoc does not know.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Project {
    Prose,
    Code,
    Ignore,
}

/// Returns how the project classifies the tag `name`, with its `@`.
/// A default tag of TypeDoc retains its reading, as `typedoc/README.md` says.
fn listed(tags: &ProjectTags, name: &str) -> Option<Project> {
    if is_default(name) {
        return None;
    }
    let bare = name.strip_prefix('@').unwrap_or(name);
    tags.list_of(bare, MatchCase::Exact).map(|list| match list {
        TagList::Prose => Project::Prose,
        TagList::Code => Project::Code,
        TagList::Ignore => Project::Ignore,
    })
}

/// These are the named tags of `HAS_USER_IDENTIFIER` in `parser.ts`, whose content opens with a name.
/// The list there also contains `@inheritDoc`, whose content produces no block here.
const NAMED: &[&str] = &["@callback", "@param", "@prop", "@property", "@template", "@typedef", "@typeParam"];

/// These are the block tags of TypeDoc whose content is a value, a name or a reference, and not a sentence.
/// The row of their content in `typedoc/README.md` names the document of each.
/// `@author`, `@see`, `@since` and `@this` are not values.
/// The manual of TypeDoc renders `@author` and `@since` as a paragraph.
/// It lists the references of `@see` with the text of the author.
/// It uses the content of `@this` as the description of the `this` parameter.
/// TypeDoc lists `@type`, `@satisfies`, `@extends` and `@augments` as tags of TypeScript, and the JSDoc reference of
/// TypeScript assigns each of them a type.
const VALUES: &[&str] = &[
    "@category",
    "@document",
    "@extends",
    "@augments",
    "@group",
    "@inheritDoc",
    "@jsx",
    "@module",
    "@mergeModuleWith",
    "@satisfies",
    "@sortStrategy",
    "@type",
    "@inlineType",
    "@preventInline",
    "@expandType",
    "@preventExpand",
    "@license",
    "@import",
];

/// This is the Markdown of each part: CommonMark with the tables of GFM.
/// TypeDoc 0.28.20 adds the rule of alerts to its parser (`githubAlertMarkdownPlugin` in `MarkedPlugin.tsx`).
/// CommonMark emits a block of raw HTML as written, so the shared HTML grammar decodes no character reference in it.
pub(super) const MARKDOWN: gfm::Format = gfm::Format {
    extensions: gfm::ExtensionSet::Tables,
    reads_alerts: true,
    elements: html::HTML,
    decodes: gfm::decodes_nothing,
    names: None,
};

/// Returns the blocks of the doc comment `comment` of TypeScript.
/// A comment that nests more than 100 levels of lists or block quotes produces a finding and no block.
pub(crate) fn read(comment: &Comment, tags: &ProjectTags) -> ReaderOutput {
    let body = text::body_of(comment);
    let code_tags = tags
        .names(TagList::Code)
        .iter()
        .map(|name| format!("@{name}"))
        .filter(|name| listed(tags, name) == Some(Project::Code))
        .collect();
    let mut parser =
        Parser { text: &body.source.text, tokens: block_lexer::tokens(&body), pos: 0, code_tags, unclosed: Vec::new() };
    let parts = parser.parts();
    let mut reader = Reader {
        body: &body,
        content_starts: BlockLead::of_text(&body.source).content_starts,
        tags,
        output: ReaderOutput::default(),
        nesting_overflow: None,
    };
    for unclosed in &parser.unclosed {
        if let Some(place) = body.source.places[unclosed.open_offset] {
            reader.output.findings.push(unclosed_tag(comment, place, &unclosed.name));
        }
    }
    // `getCommentImpl` and `getFileComment` in `src/lib/converter/comments/index.ts` drop a comment with one of these
    // block tags.
    // They drop it after the parser has read it, so its findings stay.
    if parts.iter().any(|part| part.name == "@license" || part.name == "@import") {
        // A directive, such as `tersely-ignore-file`, still has an effect in a dropped comment.
        reader.output.add_value_lines(&body.source.text, &body.source.places);
    } else {
        for part in parts {
            reader.part(part);
        }
    }
    let mut output = reader.output;
    if let Some(overflow) = reader.nesting_overflow {
        // An inline tag that does not close is a fault of its own, so its finding stays.
        output.blocks.clear();
        output.lists.clear();
        output.skips.clear();
        output.markup.clear();
        output.findings.push(nesting::comment_finding(&comment.lines, overflow, "block quotes or lists"));
        return output;
    }
    output
}

/// Returns the finding of the inline tag whose `{` is at `place` and whose name is `name`.
/// TypeDoc warns there that the tag does not close, and it reads the rest of the comment into the tag.
/// Its author fixes such a comment, so the finding is an error.
fn unclosed_tag(comment: &Comment, place: Place, name: &str) -> Finding {
    let message = format!(
        "the inline tag `{{{name}` has no closing brace, so TypeDoc reads the rest of the comment into it: close it"
    );
    malformed_finding(&comment.lines, place, message)
}

/// This struct is the text that `comrak` reads for one part, with the runs of each placeholder by its place.
#[derive(Default)]
struct Input {
    source: Source,
    replacements: BTreeMap<Place, Vec<Run>>,
}

struct Reader<'a> {
    body: &'a Body,
    content_starts: BTreeMap<LineNumber, ByteInLine>,
    tags: &'a ProjectTags,
    output: ReaderOutput,
    /// This marks the opener of the first level past the limit of nesting.
    /// The reader reads no further part after it.
    nesting_overflow: Option<NestingOverflow>,
}

impl Reader<'_> {
    fn place(&self, cell: &Cell) -> Option<Place> {
        cell.at.and_then(|at| self.body.source.places[at])
    }

    /// Adds the blocks of the part `part`, by the kind of its tag.
    fn part(&mut self, part: Part) {
        if self.nesting_overflow.is_some() {
            return;
        }
        let name = part.name.as_str();
        match part.content {
            Content::Pieces(mut pieces) => {
                if name.is_empty() {
                    self.markdown(&pieces);
                } else if NAMED.contains(&name) {
                    strip_head(&mut pieces);
                    self.markdown(&pieces);
                } else if name == "@categoryDescription" || name == "@groupDescription" {
                    self.markdown(&description_body(pieces));
                } else if VALUES.contains(&name) {
                    self.read_value(&pieces);
                } else {
                    let project = listed(self.tags, name);
                    match project {
                        Some(Project::Ignore) => self.read_value(&pieces),
                        // A code tag stays a word in its part and starts no part.
                        // So this arm reads a prose tag of the project, a prose tag of TypeDoc or an unknown tag.
                        // The manual of tags says how TypeDoc recovers from an unknown tag, and no documentation
                        // describes its content, so the content is prose.
                        Some(Project::Prose | Project::Code) | None => self.markdown(&pieces),
                    }
                }
            }
            Content::Fenced { title, pieces } => {
                self.title(&title);
                self.markdown(&pieces);
            }
            Content::Unfenced { caption, all } => {
                let mut code = all.as_slice();
                if let Some(caption) = caption {
                    let mut runs = self.runs(&caption, Kind::Prose);
                    // TypeDoc passes the caption to no parser of Markdown.
                    mark_literal(&mut runs);
                    self.heading(runs);
                    // The caption and its tags are removed from the code.
                    // `note_code` skips the line feed after them as a space.
                    let skip = "<caption>".len() + caption.len() + "</caption>".len();
                    code = &code[skip.min(code.len())..];
                }
                self.note_code(code);
            }
            Content::Value(all) => self.note_code(&all),
        }
    }

    /// Reads `pieces`, the content of a tag that contains no prose.
    fn read_value(&mut self, pieces: &[Piece]) {
        let input = self.input_of(pieces);
        self.output.add_value_lines(&input.source.text, &input.source.places);
    }

    fn note_code(&mut self, cells: &[Cell]) {
        for cell in cells.iter().filter(|cell| !is_space(cell.ch)) {
            if let Some(place) = self.place(cell) {
                self.output.skips.insert(place.line, Skip::Code);
            }
        }
    }

    /// Adds the title of an `@example` with a fence, as a heading.
    /// TypeDoc shows the title as written, so a code span retains its backticks there (`comment.tsx` of the default
    /// theme).
    /// A tag or a brace in the title draws a warning of `exampleBlock`.
    /// The text is prose, a code span is code with its backticks as markup, and a tag or a brace is markup.
    fn title(&mut self, title: &[TitleToken]) {
        let mut cells: Vec<(Kind, Cell)> = Vec::new();
        for token in title {
            match token.kind {
                Tok::Text => cells.extend(token.cells.iter().map(|cell| (Kind::Prose, *cell))),
                Tok::Code => {
                    let ticks = token.cells.iter().take_while(|cell| cell.ch == '`').count();
                    let closing =
                        token.cells.len() - token.cells.iter().rev().take_while(|cell| cell.ch == '`').count();
                    for (at, cell) in token.cells.iter().enumerate() {
                        let is_code = at >= ticks && at < closing.max(ticks);
                        cells.push((if is_code { Kind::Masked } else { Kind::Dropped }, *cell));
                    }
                }
                Tok::NewLine | Tok::Tag | Tok::Type | Tok::Open | Tok::Close => {
                    cells.extend(token.cells.iter().map(|cell| (Kind::Dropped, *cell)));
                }
            }
        }
        let first = cells.iter().position(|(_, cell)| !is_space(cell.ch)).unwrap_or(cells.len());
        let last = cells.iter().rposition(|(_, cell)| !is_space(cell.ch)).map_or(first, |at| at + 1);
        let mut runs = Vec::new();
        // A line feed in code is a break, and this loop drops the indent of the next line, as `gfm.rs` reads code.
        let mut is_in_indent = false;
        for (kind, cell) in &cells[first..last] {
            if *kind == Kind::Masked && cell.ch == '\n' {
                runs.push(Run::soft_break());
                is_in_indent = true;
            } else if is_in_indent && *kind == Kind::Masked && matches!(cell.ch, ' ' | '\t') {
            } else {
                is_in_indent = false;
                push(&mut runs, *kind, cell.ch, self.place(cell));
            }
        }
        self.heading(runs);
    }

    fn heading(&mut self, runs: Vec<Run>) {
        self.output.blocks.push(Block::of_runs(Scope::Heading(1), runs));
    }

    fn runs(&self, cells: &[Cell], kind: Kind) -> Vec<Run> {
        let mut runs = Vec::new();
        for cell in cells {
            push(&mut runs, kind, cell.ch, self.place(cell));
        }
        runs
    }

    /// Returns the text of `pieces`, with a placeholder for each word of code.
    /// The name of an inline tag determines what the tag adds to that text.
    fn input_of(&self, pieces: &[Piece]) -> Input {
        let mut input = Input::default();
        for piece in pieces {
            match piece {
                // TypeDoc inserts the text of a code part with its backticks into the Markdown, and so does the reader.
                Piece::Text(cells) | Piece::Code(cells) => {
                    for cell in cells {
                        self.add(&mut input, cell);
                    }
                }
                Piece::Word(range) => {
                    let cells: Vec<Cell> = self.body.source.text[range.clone()]
                        .char_indices()
                        .map(|(offset, ch)| Cell { ch, at: Some(range.start + offset) })
                        .collect();
                    self.code(&mut input, range.start, &cells);
                }
                Piece::Inline(inline) => self.inline(&mut input, inline),
            }
        }
        input
    }

    /// Reads `pieces` as Markdown, and adds the blocks of that Markdown.
    /// TypeDoc renders the main description and the content of each block tag as one Markdown text each, in
    /// `MarkedPlugin.tsx`.
    /// So a link definition applies only in the part that contains it.
    fn markdown(&mut self, pieces: &[Piece]) {
        let input = self.input_of(pieces);
        let mut part_output = match gfm::blocks_of(&input.source, MARKDOWN) {
            Ok(part_output) => part_output,
            Err(overflow) => {
                self.nesting_overflow = Some(overflow);
                return;
            }
        };
        for block in &mut part_output.blocks {
            let runs =
                fill_placeholders(std::mem::take(&mut block.runs), |place, _| input.replacements.get(&place).cloned());
            block.restore_runs(runs, &self.content_starts);
        }
        self.output.append(part_output);
    }

    fn add(&self, input: &mut Input, cell: &Cell) {
        add_char(&mut input.source, cell.ch, self.place(cell));
    }

    /// Adds `cells` as one word of code, whose source starts at the byte `start` of the body.
    fn code(&self, input: &mut Input, start: usize, cells: &[Cell]) {
        if !cells.is_empty() {
            self.add_placeholder(input, start, self.runs(cells, Kind::Masked));
        }
    }

    /// Adds the placeholder to the Markdown text at the byte `start` of the body, and `runs` to the replacements.
    fn add_placeholder(&self, input: &mut Input, start: usize, runs: Vec<Run>) {
        let Some(place) = self.body.source.places[start] else { return };
        input.replacements.insert(place, runs);
        push_placeholder(&mut input.source, Some(place));
    }

    /// Adds the inline tag `inline` to the Markdown text, by its name.
    /// The braces are markup, and so is the name, unless the project names the tag in `code-tags`.
    fn inline(&self, input: &mut Input, inline: &Inline) {
        let body = &inline.body;
        match inline.name.as_str() {
            // The three tags have one grammar.
            // JSDoc names `{@linkcode}` and `{@linkplain}` as synonyms of `{@link}`, and the Link page of TypeDoc
            // resolves them "with the same method as other links".
            // So the label of each is prose, and each target is a name or a URL.
            // With no label, the target is the text of the link.
            // JSDoc says that with no link text it "uses the namepath or URL as the link text".
            // So the target is one word of code in the sentence.
            // With a label, the target is only the destination of the link, as in a Markdown link.
            "@link" | "@linkplain" | "@linkcode" => {
                let chars: Vec<char> = body.iter().map(|cell| cell.ch).collect();
                let end = names::target_end(&chars);
                let mut at = end;
                while at < chars.len() && is_space(chars[at]) {
                    at += 1;
                }
                if chars.get(at) == Some(&'|') {
                    at += 1;
                }
                let label = trim_cells(&body[at..]);
                if label.is_empty() {
                    self.code(input, inline.open, &body[..end]);
                } else {
                    // `MarkedPlugin.tsx` inserts `[label](url)` or `<a href="url">label</a>` for a link with a URL.
                    // So a label that looks like the marker of a list item starts no list.
                    // The placeholder is in the place of the text before the label, and it produces no prose.
                    self.add_placeholder(input, inline.open, Vec::new());
                    for cell in label {
                        self.add(input, cell);
                    }
                }
            }
            // `{@label}` and `{@inheritDoc}` show nothing, and `{@include}` and `{@includeCode}` include another file.
            "@inheritDoc" | "@label" | "@include" | "@includeCode" => {}
            name => match listed(self.tags, name) {
                Some(Project::Ignore) => {}
                Some(Project::Code) => {
                    let mut cells: Vec<Cell> = self.body.source.text[inline.name_range.clone()]
                        .char_indices()
                        .map(|(offset, ch)| Cell { ch, at: Some(inline.name_range.start + offset) })
                        .collect();
                    if !body.is_empty() {
                        cells.push(Cell { ch: ' ', at: None });
                        cells.extend(body.iter().copied());
                    }
                    self.code(input, inline.open, &cells);
                }
                // `MarkedPlugin.tsx` inserts `{@name text}` of an unknown tag into the Markdown.
                // So its content is Markdown of the text around it.
                Some(Project::Prose) | None => {
                    for cell in body {
                        self.add(input, cell);
                    }
                }
            },
        }
    }
}

fn add_char(source: &mut Source, ch: char, place: Option<Place>) {
    source.text.push(ch);
    source.places.extend(std::iter::repeat_n(place, ch.len_utf8()));
}

fn trim_cells(cells: &[Cell]) -> &[Cell] {
    let first = cells.iter().position(|cell| !is_space(cell.ch)).unwrap_or(cells.len());
    let last = cells.iter().rposition(|cell| !is_space(cell.ch)).map_or(first, |at| at + 1);
    &cells[first..last]
}

/// Removes the head of a named tag from its first part, as `postProcessComment` does with `extractTagName`.
/// Only a first part of text contains a head, and this function removes a part that contains only the head.
fn strip_head(pieces: &mut Vec<Piece>) {
    let Some(Piece::Text(cells)) = pieces.first_mut() else { return };
    let chars: Vec<char> = cells.iter().map(|cell| cell.ch).collect();
    let end = names::head_end(&chars);
    cells.drain(..end);
    if cells.is_empty() {
        pieces.remove(0);
    }
}

/// Returns the description of `@categoryDescription` or `@groupDescription` without its first line, which names the
/// category or the group, as `Comment.splitPartsToHeaderAndBody` in `src/lib/models/Comment.ts` splits it.
/// The name ends at the first line feed of a text or code part, and before a code part with a line feed.
fn description_body(pieces: Vec<Piece>) -> Vec<Piece> {
    let feed = |piece: &Piece| match piece {
        Piece::Text(cells) | Piece::Code(cells) => cells.iter().position(|cell| cell.ch == '\n'),
        Piece::Inline(_) | Piece::Word(_) => None,
    };
    let Some(index) = pieces.iter().position(|piece| feed(piece).is_some()) else { return Vec::new() };
    let mut body: Vec<Piece> = pieces.into_iter().skip(index).collect();
    if let Some(first @ Piece::Text(_)) = body.first_mut()
        && let Some(at) = feed(first)
        && let Piece::Text(cells) = first
    {
        cells.drain(..=at);
        if cells.is_empty() {
            body.remove(0);
        }
    }
    body
}

#[cfg(test)]
mod tests;
