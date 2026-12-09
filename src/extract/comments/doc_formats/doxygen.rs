// SPDX-License-Identifier: MIT
//! This module reads Doxygen comments in C and C++ (`///`, `//!`, `/** */`, `/*! */`).
//!
//! A port of the comment parser of Clang (`clang_comment/`) reads the commands, the blocks of text and the verbatim
//! blocks.
//! It reads `\` and `@` alike, as Doxygen does.
//! Clang does not read the Markdown of Doxygen, so `cmark.rs` reads the paragraphs for code blocks and link
//! definitions.
//!
//! The roles follow the structure of the parser:
//! - A block command (`parseBlockCommand` in `CommentParser.cpp`) is markup with its words, and its paragraph is prose.
//!   A command with a version, a date, a name or a reference (ADR 22) is markup with its whole paragraph.
//! - A verbatim block (`parseVerbatimBlock`) is code between two markup commands.
//! - A verbatim line command (`parseVerbatimLine`) is markup, and its declaration is code.
//!   The title of a section or a page is a heading.
//! - HTML tags (`parseHTMLStartTag`) are markup, and the text around them is prose.
//! - A command that the table lacks is a word of the text.

use std::ops::Range;

use crate::extract::comments::doc_formats::clang_comment::lexer::{Kind, Lexer};
use crate::extract::comments::doc_formats::clang_comment::parser::{Block, Inline, Span, parse};
use crate::extract::comments::doc_formats::cmark::{Tool, text_roles};
use crate::extract::comments::doc_formats::commonmark::indent_of;
use crate::extract::comments::doc_formats::inline::{Edit, skip_spaces, skip_word, trim_stop};
use crate::extract::comments::doc_formats::{DocFormat, DocStyle, Edited, Role, Row};
use crate::extract::comments::extract::Language;
use crate::extract::text::Tags;

/// These commands take a version, a date, a name or a reference, so their whole paragraph is markup (ADR 22).
const VALUE_COMMANDS: &[&str] = &[
    "author",
    "authors",
    "copyright",
    "date",
    "headerfile",
    "see",
    "sa",
    "seealso",
    "since",
    "version",
    "satisfies",
    "verifies",
];

/// These verbatim line commands take a declaration, which is code.
const DECLARATION_COMMANDS: &[&str] = &["fn", "var", "typedef", "def", "overload", "property"];

/// Returns the number of words that precede the title of a verbatim line command, and the level of the heading.
fn title_of(command: &str) -> Option<(usize, u8)> {
    match command {
        "section" | "page" | "defgroup" | "addtogroup" | "weakgroup" => Some((1, 1)),
        "mainpage" => Some((0, 1)),
        "name" => Some((0, 2)),
        "subsection" => Some((1, 2)),
        "subsubsection" => Some((1, 3)),
        "paragraph" => Some((1, 4)),
        "subparagraph" => Some((1, 5)),
        "subsubparagraph" => Some((1, 6)),
        _ => None,
    }
}

/// The class of a part of a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Class {
    Prose,
    Html,
    Markup,
    Code,
    /// The command of a block, and its words, which start a segment of text.
    Head,
    /// The title of a heading of this level.
    Title(u8),
}

#[derive(Clone, Copy, Debug)]
struct Mark {
    start: usize,
    end: usize,
    class: Class,
}

/// What the parts of a row decide for the row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Decision {
    Blank,
    /// The row is text, and the Markdown of the paragraph decides the rest.
    Plain,
    Markup {
        tagged: bool,
    },
    Code,
    Prose {
        start: usize,
        tagged: bool,
    },
    Title {
        start: usize,
        level: u8,
    },
}

/// The rows of a comment as one text for the parser: each row has one space before it, as the text after `///` has.
struct Layout {
    /// The offset of each row in the text.
    starts: Vec<usize>,
    lens: Vec<usize>,
    text: String,
}

impl Layout {
    fn new(rows: &[Row]) -> Self {
        let mut starts = Vec::with_capacity(rows.len());
        let mut lens = Vec::with_capacity(rows.len());
        let mut text = String::new();
        for (index, row) in rows.iter().enumerate() {
            if index > 0 {
                text.push('\n');
            }
            starts.push(text.len());
            lens.push(row.text.len());
            text.push(' ');
            text.push_str(&row.text);
        }
        Self { starts, lens, text }
    }

    /// Returns the rows that `span` touches, each with the range of the span in the text of that row.
    fn places(&self, span: Span) -> Vec<(usize, Range<usize>)> {
        let mut found = Vec::new();
        for (row, (&start, &len)) in self.starts.iter().zip(&self.lens).enumerate() {
            let lo = span.start.max(start + 1);
            let hi = span.end.min(start + 1 + len);
            if lo < hi {
                found.push((row, lo - start - 1..hi - start - 1));
            }
        }
        found
    }
}

struct Reading<'a> {
    rows: &'a [Row],
    layout: Layout,
    marks: Vec<Vec<Mark>>,
    /// The rows of the paragraph of each block command: the row of its head, and the rows after it.
    paragraphs: Vec<(usize, Vec<usize>)>,
}

impl Reading<'_> {
    fn add(&mut self, span: Span, class: Class) {
        for (row, range) in self.layout.places(span) {
            self.marks[row].push(Mark { start: range.start, end: range.end, class });
        }
    }

    fn inlines(&mut self, items: &[Inline], class: Class) {
        for item in items {
            match item {
                Inline::Text(span) => self.add(*span, class),
                Inline::Html(span) => self.add(*span, if class == Class::Prose { Class::Html } else { class }),
                Inline::Command { name, command, args } => {
                    let own = if command.is_verbatim_block_end { Class::Markup } else { class };
                    self.add(*name, own);
                    for arg in args {
                        self.add(*arg, own);
                    }
                }
            }
        }
    }

    fn block(&mut self, block: &Block, tags: &Tags) {
        match block {
            Block::Paragraph(items) => self.inlines(items, Class::Prose),
            Block::Command { name, command, args, paragraph } => {
                if tags.contains(command.name) {
                    return;
                }
                self.add(*name, Class::Head);
                let heading = if command.is_par { Class::Title(4) } else { Class::Head };
                for arg in args {
                    self.add(*arg, heading);
                }
                let value = VALUE_COMMANDS.contains(&command.name);
                self.inlines(paragraph, if value { Class::Head } else { Class::Prose });
                let head_row = self.layout.places(*name).first().map_or(0, |place| place.0);
                let mut rows: Vec<usize> = Vec::new();
                for item in paragraph {
                    let span = match item {
                        Inline::Text(span) | Inline::Html(span) => *span,
                        Inline::Command { name, .. } => *name,
                    };
                    rows.extend(self.layout.places(span).into_iter().map(|place| place.0));
                }
                rows.sort_unstable();
                rows.dedup();
                self.paragraphs.push((head_row, rows));
            }
            Block::Verbatim { name, lines, end, .. } => {
                self.add(*name, Class::Markup);
                for (index, line) in lines.iter().enumerate() {
                    let attributes = index == 0
                        && line.start == name.end
                        && self.layout.text.as_bytes().get(line.start) == Some(&b'{');
                    let close = if attributes {
                        self.layout.text[line.start..line.end].find('}').map(|at| line.start + at + 1)
                    } else {
                        None
                    };
                    if let Some(close) = close {
                        self.add(Span { start: line.start, end: close }, Class::Markup);
                        self.add(Span { start: close, end: line.end }, Class::Code);
                    } else {
                        self.add(*line, Class::Code);
                    }
                }
                if let Some(end) = end {
                    self.add(*end, Class::Markup);
                }
            }
            Block::Line { name, command, text } => {
                if tags.contains(command.name) {
                    return;
                }
                self.add(*name, Class::Markup);
                if DECLARATION_COMMANDS.contains(&command.name) {
                    self.add(*text, Class::Code);
                } else if let Some((skip, level)) = title_of(command.name) {
                    let bytes = &self.layout.text.as_bytes()[text.start..text.end];
                    let mut at = 0;
                    for _ in 0..skip {
                        at = skip_word(&self.layout.text[text.start..text.end], at);
                    }
                    at = skip_spaces(&self.layout.text[text.start..text.end], at).min(bytes.len());
                    self.add(Span { start: text.start, end: text.start + at }, Class::Markup);
                    self.add(Span { start: text.start + at, end: text.end }, Class::Title(level));
                } else {
                    self.add(*text, Class::Markup);
                }
            }
        }
    }

    /// Decides row `index` from its marks.
    fn decide(&self, index: usize) -> Decision {
        let text = &self.rows[index].text;
        let mut marks: Vec<Mark> = self.marks[index]
            .iter()
            .copied()
            .filter(|mark| !text.get(mark.start..mark.end).unwrap_or("").trim().is_empty())
            .collect();
        marks.sort_by_key(|mark| mark.start);
        let Some(first) = marks.first() else {
            return if text.trim().is_empty() { Decision::Blank } else { Decision::Plain };
        };
        if first.class == Class::Prose {
            return Decision::Plain;
        }
        let tagged = marks.iter().any(|mark| mark.class == Class::Head);
        let Some(at) = marks.iter().position(|mark| matches!(mark.class, Class::Prose | Class::Title(_))) else {
            let code = marks.iter().any(|mark| mark.class == Class::Code);
            return if code { Decision::Code } else { Decision::Markup { tagged } };
        };
        let mark = marks[at];
        let start = mark.start + (text[mark.start..mark.end].len() - text[mark.start..mark.end].trim_start().len());
        if let Class::Title(level) = mark.class {
            return Decision::Title { start, level };
        }
        Decision::Prose { start, tagged: marks[..at].iter().any(|mark| mark.class == Class::Head) }
    }
}

/// Puts `# ` before the title that starts at `start`, as the heading of Markdown that the reader of Markdown reads.
fn heading(row: &mut Row, start: usize, level: u8) {
    let hashes = format!("{} ", "#".repeat(usize::from(level)));
    row.text.insert_str(start, &hashes);
    row.columns.splice(start..start, std::iter::repeat_n(None, hashes.len()));
}

fn read_doxygen(rows: &mut [Row], tags: &Tags) {
    let layout = Layout::new(rows);
    let blocks = parse(&layout.text);
    let mut reading = Reading { rows, marks: vec![Vec::new(); rows.len()], layout, paragraphs: Vec::new() };
    for block in &blocks {
        reading.block(block, tags);
    }
    let decisions: Vec<Decision> = (0..rows.len()).map(|index| reading.decide(index)).collect();
    let paragraphs = std::mem::take(&mut reading.paragraphs);
    // The Markdown of Doxygen reads the text of the paragraphs.
    // A head with no text is a placeholder for its paragraph.
    let code_rows = indented_code(rows, &decisions);
    let texts: Vec<String> = decisions
        .iter()
        .zip(rows.iter())
        .enumerate()
        .map(|(index, (decision, row))| match *decision {
            Decision::Plain if code_rows[index] => format!("    {}", row.text.trim_start()),
            Decision::Prose { start, .. } => row.text[start..].to_string(),
            Decision::Markup { tagged: true } if row.text.trim_start().starts_with(['@', '\\']) => "x".to_string(),
            Decision::Plain | Decision::Markup { tagged: true } => row.text.trim_start().to_string(),
            _ => String::new(),
        })
        .collect();
    let markdown = text_roles(&texts.iter().map(String::as_str).collect::<Vec<_>>(), Tool::Doxygen);
    for (index, row) in rows.iter_mut().enumerate() {
        match (decisions[index], markdown[index]) {
            (Decision::Blank, _) => {}
            (Decision::Markup { tagged: true }, Some(Role::Code)) => row.code(),
            (Decision::Markup { tagged }, _) => {
                if tagged {
                    row.tag_markup();
                } else {
                    row.markup();
                }
            }
            (Decision::Code, _) | (_, Some(Role::Code)) => row.code(),
            (Decision::Plain, _) if code_rows[index] => row.code(),
            (_, Some(Role::Markup)) => row.markup(),
            (Decision::Plain, _) => {}
            (Decision::Prose { start, tagged }, _) => {
                if tagged {
                    row.prose_from(start, true);
                } else {
                    row.prose_at(start);
                }
            }
            (Decision::Title { start, level }, _) => {
                heading(row, start, level);
                row.prose_from(start, false);
            }
        }
    }
    for (head, rest) in paragraphs {
        if rows[head].role == Some(Role::Markup) && rows[head].tagged {
            for index in rest.into_iter().filter(|&index| index != head) {
                if rows[index].role.is_none() && !rows[index].blank() {
                    rows[index].tag_continuation();
                }
            }
        }
    }
    for row in rows.iter_mut() {
        if row.role.is_none() && indent_of(&row.text) > 0 {
            row.role = Some(Role::Prose);
        }
    }
}

/// Returns the source column of the first character of `row` that is no blank.
fn column_of(row: &Row) -> usize {
    let lead = row.text.len() - row.text.trim_start().len();
    row.columns
        .get(lead)
        .copied()
        .flatten()
        .map_or_else(|| indent_of(&row.text), |column| usize::try_from(column).unwrap_or(0))
}

/// Finds the rows of indented code by the rule that Doxygen 1.18.0 shows.
/// A row after a blank row is code when its column is 4 beyond the column of the row before the blank row.
/// The rows after a code row stay code while they keep that indent.
/// CommonMark counts from the margin, so the rows of text go to it without an indent.
fn indented_code(rows: &[Row], decisions: &[Decision]) -> Vec<bool> {
    let mut code = vec![false; rows.len()];
    let is_text = |index: usize| {
        matches!(decisions[index], Decision::Plain | Decision::Prose { .. } | Decision::Markup { tagged: true })
    };
    // The start of the comment counts as a blank row after a row at the margin of the comment.
    // The first row is not the margin: the text of `/** text` starts after the marker.
    let mut previous = (1..rows.len()).filter(|&index| is_text(index)).map(|index| column_of(&rows[index])).min();
    let mut base: Option<usize> = None;
    let mut after_blank = rows.is_empty() || !is_text(0);
    for (index, row) in rows.iter().enumerate() {
        if !is_text(index) {
            after_blank = true;
            continue;
        }
        let column = column_of(row);
        let threshold = match (base, previous) {
            (Some(floor), _) => Some(floor),
            (None, Some(before)) if after_blank => Some(before + 4),
            _ => None,
        };
        let in_code = threshold.is_some_and(|floor| column >= floor);
        if in_code {
            base = threshold;
            code[index] = true;
        } else {
            base = None;
            previous = Some(column);
        }
        after_blank = false;
    }
    code
}

/// Returns the end of the word that starts at or after `at`, and its start.
fn word_after(text: &str, at: usize) -> Option<(usize, usize)> {
    let start = skip_spaces(text, at);
    let end = skip_word(text, start);
    (end > start).then_some((start, end))
}

/// Cleans the text of one row for the reader of Markdown.
/// It unescapes the escapes of the lexer, and it rewrites the words of the inline commands and the verbatim spans.
fn clean_doxygen(text: &str, columns: &[Option<u32>]) -> Option<Edited> {
    let mut lexer = Lexer::new(text);
    let mut edit = Edit::new(text, columns);
    loop {
        let token = lexer.lex();
        match token.kind {
            Kind::Eof => break,
            Kind::Text => {
                let raw = &text[token.start..token.end];
                if raw.len() >= 2 && raw.starts_with(['\\', '@']) {
                    edit.keep(token.start);
                    edit.drop(token.start + 1);
                }
            }
            Kind::BackslashCommand | Kind::AtCommand => {
                let Some(command) = token.command.filter(|command| command.is_inline) else {
                    continue;
                };
                edit.keep(token.start);
                let Some((start, end)) = word_after(text, token.end).filter(|_| command.num_args > 0) else {
                    if command.name == "n" || command.name == "endlink" {
                        edit.drop(token.end);
                    }
                    continue;
                };
                match command.name {
                    "c" | "p" => edit.code(start, trim_stop(text, start, end), trim_stop(text, start, end)),
                    "a" | "e" | "em" | "b" => edit.drop(start),
                    "ref" | "subpage" | "refitem" | "cite" => {
                        let quoted = text[end..].trim_start().starts_with('"');
                        if quoted {
                            edit.drop(skip_spaces(text, end));
                        } else {
                            edit.code(start, trim_stop(text, start, end), trim_stop(text, start, end));
                        }
                    }
                    _ => edit.drop(end),
                }
            }
            Kind::VerbatimBlockBegin => {
                edit.keep(token.start);
                let mut inner = None;
                let mut until = token.end;
                loop {
                    let next = lexer.lex();
                    match next.kind {
                        Kind::VerbatimBlockLine => {
                            inner = Some((next.start, next.end));
                            until = next.end;
                        }
                        Kind::VerbatimBlockEnd => {
                            until = next.end;
                            break;
                        }
                        _ => break,
                    }
                }
                match inner {
                    Some((start, end)) => edit.code(start, end, until),
                    None => edit.drop(until),
                }
            }
            Kind::VerbatimLineName => {
                // A command at the start of the row is the tag of the project, which the classifier reads.
                if text[..token.start].trim().is_empty() {
                    break;
                }
                edit.keep(token.start);
                edit.drop(text.len());
                break;
            }
            _ => {}
        }
    }
    edit.done()
}

pub(crate) struct Doxygen;

impl DocFormat for Doxygen {
    fn languages(&self) -> &'static [Language] {
        &[Language::C, Language::Cpp]
    }

    fn markers(&self) -> &'static [&'static str] {
        &["///", "//!", "/**", "/*!"]
    }

    fn read(&self, rows: &mut [Row], tags: &Tags, _style: DocStyle) {
        read_doxygen(rows, tags);
    }

    fn clean(&self, text: &str, columns: &[Option<u32>]) -> Option<Edited> {
        clean_doxygen(text, columns)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extract::comments::doc_formats::testing::{applied, tags_of};
    use crate::extract::document::places_of;

    fn rows_of(lines: &[&str]) -> Vec<Row> {
        lines
            .iter()
            .enumerate()
            .map(|(number, text)| Row::new(number + 1, (*text).to_string(), places_of(text, 0), "///"))
            .collect()
    }

    /// Returns the decision of each row: `markup`, `code`, `plain` (no role), `prose` or `prose@N` from byte N.
    /// A `*` marks a row that begins a segment after the head of a tag.
    fn read_with(lines: &[&str], tags: &Tags) -> Vec<String> {
        let mut rows = rows_of(lines);
        read_doxygen(&mut rows, tags);
        rows.iter()
            .map(|row| {
                let flag = if row.tagged { "*" } else { "" };
                match row.role {
                    None => "plain".to_string(),
                    Some(Role::Markup) => format!("markup{flag}"),
                    Some(Role::Code) => "code".to_string(),
                    Some(Role::Prose) if row.start > 0 => format!("prose@{}{flag}", row.start),
                    Some(Role::Prose) => format!("prose{flag}"),
                }
            })
            .collect()
    }

    fn read(lines: &[&str]) -> Vec<String> {
        read_with(lines, &Tags::default())
    }

    fn cleaned(text: &str) -> String {
        applied(clean_doxygen, text, &places_of(text, 0)).0
    }

    #[test]
    fn a_block_command_is_markup_with_its_words_and_its_paragraph_is_prose() {
        // `Parser::parseBlockCommand`: `\param` takes a direction and a name, `\retval` one word, `\throws` a type.
        // Doxygen 1.18.0 puts the text after the words in `parameterdescription` and `detaileddescription`.
        let lines = [
            "@brief Sums the rows.",
            "@param[in] table The table.",
            "@tparam T The type.",
            "@retval 0 On success.",
            "@throws std::runtime_error If it fails.",
            "@return The sum.",
        ];
        assert_eq!(read(&lines), ["prose@7*", "prose@17*", "prose@10*", "prose@10*", "prose@27*", "prose@8*"]);
    }

    #[test]
    fn a_backslash_and_an_at_sign_start_a_command_alike() {
        // `Lexer::lexCommentText` reads `\` and `@` as the same command.
        assert_eq!(read(&["\\param x The value."]), read(&["@param x The value."]));
        assert_eq!(read(&["\\since 1.5"]), ["markup*"]);
    }

    #[test]
    fn a_head_with_no_text_is_markup_and_the_next_rows_continue_its_paragraph() {
        // `parseBlockCommand` takes the following text tokens, across a newline, as the paragraph of the command.
        assert_eq!(
            read(&["@param n", "  the count", "  of items.", "", "Next paragraph."]),
            ["markup*", "prose*", "prose*", "plain", "plain"]
        );
        assert_eq!(read(&["@brief", "Sums the rows."]), ["markup*", "prose*"]);
    }

    #[test]
    fn a_command_of_a_value_makes_its_whole_paragraph_markup() {
        // ADR 22: a version, a date, a name or a reference is markup.
        // Doxygen renders them as text of a `simplesect`.
        let lines = ["@since 1.5", "@see Other", "  and More.", "", "@author A. Writer", "@date 2026-12-08"];
        assert_eq!(read(&lines), ["markup*", "markup*", "markup*", "plain", "markup*", "markup*"]);
    }

    #[test]
    fn a_verbatim_block_is_code_between_two_markup_commands() {
        // `parseVerbatimBlock`: Doxygen 1.18.0 gives the lines of `\code` as a `programlisting`.
        let lines = ["Text.", "@code{.cpp}", "int x = 1;", "", "  y();", "@endcode", "More text."];
        assert_eq!(read(&lines), ["plain", "markup", "code", "plain", "code", "markup", "plain"]);
        assert_eq!(read(&["\\verbatim", "@param x", "\\endverbatim"]), ["markup", "code", "markup"]);
        // Doxygen 1.18.0 ends a `\code` block at `@endcode`, and a block ends only at its own end command.
        assert_eq!(read(&["\\code", "x", "@endcode", "y"]), ["markup", "code", "markup", "plain"]);
        assert_eq!(read(&["@code", "x", "@endverbatim", "y"]), ["markup", "code", "code", "code"]);
    }

    #[test]
    fn text_on_the_line_of_a_verbatim_command_is_in_the_block() {
        // `setupAndLexVerbatimBlock` keeps the rest of the line in the block, and `lexVerbatimBlockFirstLine` ends it.
        assert_eq!(read(&["@code int x; @endcode"]), ["code"]);
        assert_eq!(read(&["@endcode Then text."]), ["prose@9"]);
    }

    #[test]
    fn the_title_of_a_section_is_a_heading_of_markdown() {
        // `parseVerbatimLine` takes the rest of the line.
        // The label is markup, and Doxygen 1.18.0 renders the rest as `title`.
        let mut rows = rows_of(&[
            "@section sec_one Section One",
            "@subsection sub Sub",
            "@page main The Page",
            "@par Heading",
            "Body.",
        ]);
        read_doxygen(&mut rows, &Tags::default());
        assert_eq!(rows[0].text[rows[0].start..], *"# Section One");
        assert_eq!(rows[1].text[rows[1].start..], *"## Sub");
        assert_eq!(rows[2].text[rows[2].start..], *"# The Page");
        assert_eq!(rows[3].text[rows[3].start..], *"#### Heading");
        assert_eq!(rows[0].columns.len(), rows[0].text.len());
        assert_eq!(rows[0].columns[rows[0].start + 2], Some(17));
    }

    #[test]
    fn a_verbatim_line_command_is_markup_and_a_declaration_is_code() {
        // `parseVerbatimLine`: `\ingroup` and `\file` take a line of names, and `\fn` takes a declaration.
        assert_eq!(
            read(&["@ingroup core graphics", "@file a.h", "@fn int f(int a)", "@section only_label"]),
            ["markup", "markup", "code", "markup"]
        );
    }

    #[test]
    fn an_unknown_command_is_a_word_of_the_text() {
        // `Lexer::lexCommentText` forms `unknown_at_command`, and `parseParagraphOrBlockCommand` keeps it as text.
        // ADR 22: the project declares its own commands with `line-tags` and `paragraph-tags`.
        assert_eq!(read(&["@whatever value", "More."]), ["plain", "plain"]);
        let tags = tags_of(&["whatever"], &[]);
        assert_eq!(read_with(&["@whatever value", "More."], &tags), ["plain", "plain"]);
    }

    #[test]
    fn a_tag_of_the_project_wins_over_a_command_of_the_table() {
        // The project names `see` and `note` as its own tags, so the classifier reads those rows.
        let tags = tags_of(&["see"], &["note"]);
        assert_eq!(read_with(&["@see Other", "@note Text.", "@since 1"], &tags), ["plain", "plain", "markup*"]);
    }

    #[test]
    fn html_tags_are_markup_and_the_text_around_them_is_prose() {
        // `Parser::parseHTMLStartTag` and `parseHTMLEndTag`.
        assert_eq!(
            read(&["<ul>", "  <li>item</li>", "</ul>", "<a href=\"x\"", "  title=\"y\">link</a>"]),
            ["markup", "prose@6", "markup", "markup", "prose@12"]
        );
        // Doxygen 1.18.0 reads `<T>` as text and not as a tag.
        assert_eq!(read(&["<T> is a type."]), ["plain"]);
    }

    #[test]
    fn markdown_code_and_link_definitions_come_from_the_markdown_of_the_paragraphs() {
        // Doxygen 1.18.0 gives an indented block after a blank row as `verbatim`, and a fence as `programlisting`.
        let lines = ["Text.", "", "    indented", "", "```", "fenced", "```", "", "[x]: https://example.org"];
        assert_eq!(read(&lines), ["plain", "plain", "code", "plain", "code", "code", "code", "plain", "markup"]);
        // An indented row after a paragraph row continues the paragraph, also after the head of a command.
        assert_eq!(
            read(&["@brief", "    continues", "", "Text.", "    continues"]),
            ["markup*", "prose*", "plain", "plain", "prose"]
        );
    }

    #[test]
    fn indented_code_counts_from_the_row_before_the_blank_row() {
        // Doxygen 1.18.0: a row after a blank row is code only 4 columns beyond the row before it.
        assert_eq!(read(&["text", "", "    code", "", "    more code"]), ["plain", "plain", "code", "plain", "code"]);
        assert_eq!(read(&["    text", "", "    same indent"]), ["prose", "plain", "prose"]);
        assert_eq!(read(&["", "    code at the start", "", "Text."]), ["plain", "code", "plain", "plain"]);
        assert_eq!(
            read(&["text", "", "  two", "", "    four after two"]),
            ["plain", "plain", "prose", "plain", "prose"]
        );
        assert_eq!(read(&["text", "  two", "", "      six after two"]), ["plain", "prose", "plain", "code"]);
    }

    #[test]
    fn the_text_of_a_formula_and_the_inline_commands_leave_the_prose() {
        // `\f$` is a verbatim block of `lexCommentText`.
        assert_eq!(cleaned("Where \\f$x^2\\f$ is the square."), "Where `x^2` is the square.");
        assert_eq!(cleaned("Reads \\c next, \\p row and \\e that."), "Reads `next`, `row` and that.");
        assert_eq!(cleaned("It reads \\ref Row \"a row\" and \\ref Col."), "It reads \"a row\" and `Col`.");
        assert_eq!(cleaned("Mail \\@x and a \\\\ slash."), "Mail @x and a \\ slash.");
        assert_eq!(cleaned("Plain text."), "Plain text.");
    }

    #[test]
    fn a_command_at_the_start_of_the_text_is_left_to_the_project() {
        // The tag of a project reaches the classifier as a verbatim line command, and `clean` keeps it.
        assert_eq!(cleaned("@overload"), "@overload");
    }

    #[test]
    fn the_columns_of_edited_text_stay_one_for_each_byte() {
        let text = "\u{3b1} \\c \u{3b2}\u{3b3}. end";
        let (out, columns) = applied(clean_doxygen, text, &places_of(text, 0));
        assert_eq!(out, "\u{3b1} `\u{3b2}\u{3b3}`. end");
        assert_eq!(columns.len(), out.len());
    }
}

/// Reads a source text with the classifier of a check and returns its prose, for the tests of the format readers.
#[cfg(test)]
pub(crate) mod fixtures {
    use std::collections::BTreeSet;

    use crate::extract::comments::classify::{Classified, classify, mark_code, own_code_lines};
    use crate::extract::comments::doc_formats::DocStyle;
    use crate::extract::comments::extract::{comments_of, language_of};
    use crate::extract::text::Tags;

    pub(crate) type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

    /// Returns the project tags of a configuration: the line tags and the paragraph tags.
    pub(crate) fn tags(line: &[&str], paragraph: &[&str]) -> Tags {
        Tags::new(line.iter().copied(), paragraph.iter().copied())
    }

    /// Returns the classified comments of the file `name`.
    pub(crate) fn classified_of(name: &str, text: &str, tags: &Tags) -> TestResult<Classified> {
        let lines: Vec<String> = text.lines().map(str::to_string).collect();
        let mut comments = comments_of(name, text).ok_or_else(|| format!("no comments are read in {name}"))?;
        let language = language_of(name);
        let style = DocStyle::default();
        let own = own_code_lines(&lines, &comments, language, style);
        mark_code(&mut comments, &own);
        Ok(classify(&lines, &comments, &BTreeSet::new(), tags, language, style))
    }

    /// Returns the trimmed text of each prose segment of the file `name`.
    pub(crate) fn prose_of(name: &str, text: &str, tags: &Tags) -> TestResult<Vec<String>> {
        let classified = classified_of(name, text, tags)?;
        Ok(classified.segments.iter().map(|segment| segment.text().trim().to_string()).collect())
    }

    /// Returns a doc comment of a style: `///`, `//!`, `/**` or `/*!`.
    pub(crate) fn block(style: &str, lines: &[&str]) -> String {
        if style == "///" || style == "//!" {
            return lines.iter().map(|line| format!("{style} {line}").trim_end().to_string() + "\n").collect();
        }
        let body: String = lines.iter().map(|line| format!(" * {line}").trim_end().to_string() + "\n").collect();
        format!("{style}\n{body} */\n")
    }
}
