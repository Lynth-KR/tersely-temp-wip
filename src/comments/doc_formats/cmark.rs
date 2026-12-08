// SPDX-License-Identifier: MIT
//! This module gives each row of a Markdown doc comment the role that the Markdown parser of its doc tool gives it.
//!
//! The tool parses the text of the comment as CommonMark, and `pulldown-cmark` is the parser of rustdoc.
//! Its offsets tell which rows hold code and which hold a link reference definition.
//! The rows of tags, callouts, and commands belong to the readers of the formats, which call this module for the body.

use std::ops::Range;

use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag};

use crate::comments::doc_formats::{Role, Row};
use crate::text::match_tag;

/// This enum names the doc tool whose Markdown parser the roles follow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tool {
    /// The tool is rustdoc.
    /// `main_body_opts` in `compiler/rustc_resolve/src/rustdoc.rs` sets the options of its parse.
    Rustdoc,
    /// The tool is Swift `DocC`, which parses with cmark-gfm.
    /// `parseString` in `Sources/Markdown/Parser/CommonMarkConverter.swift` of swift-markdown sets the options.
    Swift,
    /// The tool is Javadoc with Markdown comments (JEP 467).
    /// `DocCommentParser` of javac separates the block tags, and a Markdown parser reads the rest.
    JavadocMarkdown,
}

impl Tool {
    /// Returns the extensions that the tool enables.
    /// Smart punctuation changes no line, so no tool sets it here.
    fn options(self) -> Options {
        match self {
            // `main_body_opts` enables tables, footnotes, strikethrough, task lists and smart punctuation.
            Self::Rustdoc => {
                Options::ENABLE_TABLES
                    | Options::ENABLE_FOOTNOTES
                    | Options::ENABLE_STRIKETHROUGH
                    | Options::ENABLE_TASKLISTS
            }
            // `parseString` attaches the cmark-gfm extensions `table`, `strikethrough` and `tasklist`.
            Self::Swift => Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS,
            // JEP 467 says that simple GFM pipe tables are supported.
            Self::JavadocMarkdown => Options::ENABLE_TABLES,
        }
    }

    /// Reports whether the tool separates a block tag, a line that opens with `@`, before the parse.
    /// `DocCommentParser.blockTags` of javac separates the tags, and the Markdown parser reads each part.
    fn splits_block_tags(self) -> bool {
        self == Self::JavadocMarkdown
    }
}

/// Removes the indent that all non-blank rows share, as the pass `unindent_doc_fragments` of rustdoc does.
/// It counts the spaces and tabs that lead a row, as `unindent_doc_fragments` counts them, and removes that many bytes.
/// The rows hold the text after the marker, with its space.
/// The `add` of `unindent_doc_fragments` raises the indent of a `#[doc = ""]` fragment only, and a comment holds none.
pub(crate) fn unindent_rustdoc(rows: &mut [Row]) {
    let common = rows.iter().filter(|row| !row.blank()).map(|row| leading_blanks(&row.text)).min().unwrap_or(0);
    if common == 0 {
        return;
    }
    for row in rows.iter_mut().filter(|row| !row.blank()) {
        row.trim_leading(common);
    }
}

/// Counts the spaces and tabs that lead `text`.
fn leading_blanks(text: &str) -> usize {
    text.chars().take_while(|ch| matches!(ch, ' ' | '\t')).count()
}

/// Returns the role of each row of `rows`.
/// A row of a code block is `Code`, a row of a link reference definition is `Markup`, and the rest is `None`.
/// An HTML block, a table, and a footnote definition keep `None`, as in the readers that read them before.
pub(crate) fn body_roles(rows: &[Row], tool: Tool) -> Vec<Option<Role>> {
    let texts: Vec<&str> = rows.iter().map(|row| row.text.as_str()).collect();
    let whole = roles_of(&texts, tool.options());
    if !tool.splits_block_tags() {
        return whole;
    }
    // A line that opens with `@` outside code starts a block tag, and the text of the tag is a part of its own.
    let starts: Vec<usize> = rows
        .iter()
        .enumerate()
        .filter(|(index, row)| {
            whole[*index] != Some(Role::Code) && match_tag(&row.text).is_some_and(|tag| tag.sigil == '@')
        })
        .map(|(index, _)| index)
        .collect();
    let mut cuts = starts.clone();
    if cuts.first() != Some(&0) {
        cuts.insert(0, 0);
    }
    let mut roles = vec![None; rows.len()];
    for (k, &begin) in cuts.iter().enumerate() {
        let end = cuts.get(k + 1).copied().unwrap_or(rows.len());
        let mut part = texts[begin..end].to_vec();
        let tagged = starts.contains(&begin);
        if tagged {
            // The head of the tag is no Markdown: the part starts at the text after the name of the tag.
            let head = match_tag(&rows[begin].text).map_or(0, |tag| tag.end);
            part[0] = rows[begin].text[head..].trim_start();
        }
        roles[begin..end].copy_from_slice(&roles_of(&part, tool.options()));
        if tagged {
            roles[begin] = None;
        }
    }
    roles
}

/// Parses `lines` as one CommonMark text and returns the role of each line.
fn roles_of(lines: &[&str], options: Options) -> Vec<Option<Role>> {
    let text = lines.join("\n");
    let mut starts = Vec::with_capacity(lines.len());
    let mut offset = 0;
    for line in lines {
        starts.push(offset);
        offset += line.len() + 1;
    }
    let line_of = |at: usize| starts.partition_point(|&start| start <= at).saturating_sub(1);
    let span_of = |range: &Range<usize>| line_of(range.start)..=line_of(range.end.saturating_sub(1).max(range.start));
    let mut roles = vec![None; lines.len()];
    let mut parser = Parser::new_ext(&text, options).into_offset_iter();
    for (event, range) in parser.by_ref() {
        if let Event::Start(Tag::CodeBlock(kind)) = event {
            let fenced = matches!(kind, CodeBlockKind::Fenced(_));
            let span = span_of(&range);
            // The range of a fence that its container ends can include the blank rows after its last line.
            let last = span.clone().rev().find(|&index| !lines[index].trim().is_empty()).unwrap_or(*span.start());
            for index in span.filter(|&index| index <= last) {
                // A blank row inside indented code is no code, as it was before: it ends no block and starts none.
                if fenced || !lines[index].trim().is_empty() {
                    roles[index] = Some(Role::Code);
                }
            }
        }
    }
    for (_, definition) in parser.reference_definitions().iter() {
        for index in span_of(&definition.span) {
            if roles[index].is_none() {
                roles[index] = Some(Role::Markup);
            }
        }
    }
    roles
}

/// Marks the rows of a Markdown doc comment that no other rule decided, with the roles of the parser of `tool`.
/// `visit` sees each row that is no code and no definition, before its indent decides.
/// A row with an indent that has no role is prose, because the indent of a line after a paragraph continues it.
pub(crate) fn read_body(rows: &mut [Row], tool: Tool, mut visit: impl FnMut(&mut Row)) {
    let roles = body_roles(rows, tool);
    for (row, role) in rows.iter_mut().zip(roles) {
        if row.role.is_some() {
            continue;
        }
        if role.is_some() {
            row.role = role;
            continue;
        }
        visit(row);
        if row.role.is_none() && crate::comments::doc_formats::commonmark::indent_of(&row.text) > 0 {
            row.role = Some(Role::Prose);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::places_of;

    const CODE: Option<Role> = Some(Role::Code);
    const MARKUP: Option<Role> = Some(Role::Markup);

    fn rows_of(texts: &[&str]) -> Vec<Row> {
        texts
            .iter()
            .enumerate()
            .map(|(number, text)| Row::new(number + 1, (*text).to_string(), places_of(text, 0), "///"))
            .collect()
    }

    fn roles(tool: Tool, texts: &[&str]) -> Vec<Option<Role>> {
        body_roles(&rows_of(texts), tool)
    }

    fn rust(texts: &[&str]) -> Vec<Option<Role>> {
        roles(Tool::Rustdoc, texts)
    }

    // The cases below are the gaps of the line-by-line reader.
    // Each role is the one that `pulldown-cmark`, the parser of rustdoc, gives, and goldmark gives the same.

    #[test]
    fn a_list_ends_at_the_content_column_of_its_item() {
        assert_eq!(rust(&["10. colour", "", "  colour", "", "    colour"]), [None, None, None, None, CODE]);
        assert_eq!(rust(&["-   colour", "", "  colour", "", "    colour"]), [None, None, None, None, CODE]);
    }

    #[test]
    fn code_in_an_item_counts_four_columns_from_its_content_column() {
        assert_eq!(rust(&["- colour", "", "      colour"]), [None, None, CODE]);
        assert_eq!(rust(&["- colour", "", "    colour"]), [None, None, None]);
        assert_eq!(rust(&["10. colour", "", "        colour"]), [None, None, CODE]);
    }

    #[test]
    fn a_closing_fence_indented_four_columns_does_not_close() {
        assert_eq!(rust(&["```", "colour", "    ```", "colour"]), [CODE, CODE, CODE, CODE]);
    }

    #[test]
    fn indented_code_follows_every_block_but_a_paragraph() {
        assert_eq!(rust(&["# head", "    colour"]), [None, CODE]);
        assert_eq!(rust(&["```", "x", "```", "    colour"]), [CODE, CODE, CODE, CODE]);
        assert_eq!(rust(&["* * *", "    colour"]), [None, CODE]);
        assert_eq!(rust(&["head", "---", "    colour"]), [None, None, CODE]);
        assert_eq!(rust(&["text", "    colour"]), [None, None]);
    }

    #[test]
    fn a_thematic_break_is_no_item() {
        assert_eq!(rust(&["* * *", "", "    colour"]), [None, None, CODE]);
        assert_eq!(rust(&["- - -", "", "    colour"]), [None, None, CODE]);
    }

    #[test]
    fn a_fence_in_a_list_ends_with_the_item_and_a_stale_list_opens_none() {
        assert_eq!(rust(&["- ```", "  colour", "", "colour"]), [CODE, CODE, None, None]);
        assert_eq!(
            rust(&["-   colour", "", "  colour", "", "    ```", "colour after"]),
            [None, None, None, None, CODE, None]
        );
    }

    #[test]
    fn a_fence_in_a_quote_is_code() {
        assert_eq!(rust(&["> ```", "> colour", "", "text"]), [CODE, CODE, None, None]);
    }

    #[test]
    fn an_html_block_holds_no_code() {
        assert_eq!(rust(&["<div>", "```", "x", "</div>"]), [None, None, None, None]);
        assert_eq!(rust(&["<div>", "", "    colour", "</div>"]), [None, None, CODE, None]);
    }

    #[test]
    fn a_link_definition_is_markup_where_a_paragraph_may_start() {
        assert_eq!(rust(&["# head", "[a]: colour"]), [None, MARKUP]);
        assert_eq!(rust(&["- [a]: colour"]), [MARKUP]);
        assert_eq!(rust(&["[a]:", "colour"]), [MARKUP, MARKUP]);
        assert_eq!(rust(&["[a", "b]: colour"]), [MARKUP, MARKUP]);
        assert_eq!(rust(&["[a]: colour", "\"title colour\""]), [MARKUP, MARKUP]);
        assert_eq!(rust(&["[a\\]b]: colour"]), [MARKUP]);
        assert_eq!(rust(&["text", "[a]: colour"]), [None, None]);
    }

    #[test]
    fn a_line_that_is_no_definition_stays_prose() {
        assert_eq!(rust(&["[a]: colour junk"]), [None]);
        assert_eq!(rust(&["[ ]: colour"]), [None]);
        assert_eq!(rust(&["[a]: colour \"title\" junk"]), [None]);
    }

    #[test]
    fn a_fence_keeps_its_blank_rows_and_indented_code_does_not() {
        assert_eq!(rust(&["```", "", "x"]), [CODE, CODE, CODE]);
        assert_eq!(rust(&["    a", "", "    b"]), [CODE, None, CODE]);
    }

    #[test]
    fn the_extensions_of_each_tool_decide_the_roles() {
        // The sources are `main_body_opts` in `compiler/rustc_resolve/src/rustdoc.rs`, `parseString` in
        // `Sources/Markdown/Parser/CommonMarkConverter.swift` of swift-markdown, and JEP 467.
        // `main_body_opts` of rustdoc enables footnotes, so `[^a]: x` is a footnote and no definition.
        // `parseString` of swift-markdown attaches no footnote extension, so the line is a definition there.
        assert_eq!(roles(Tool::Rustdoc, &["[^a]: colour"]), [None]);
        assert_eq!(roles(Tool::Swift, &["[^a]: colour"]), [MARKUP]);
        assert!(
            Tool::Rustdoc
                .options()
                .contains(Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS)
        );
        assert!(
            Tool::Swift
                .options()
                .contains(Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS)
        );
        assert_eq!(Tool::JavadocMarkdown.options(), Options::ENABLE_TABLES);
    }

    #[test]
    fn javadoc_separates_a_block_tag_before_the_parse() {
        // `DocCommentParser.blockTags` of javac in `com/sun/tools/javac/parser` separates the tags.
        let tool = Tool::JavadocMarkdown;
        // The tag line is no paragraph continuation, so the four columns after it are code only after a blank line.
        assert_eq!(roles(tool, &["Does.", "@param x the x", "        wrapped"]), [None, None, None]);
        // A tag that follows a paragraph with no blank line is a tag, and the text of the tag starts a part.
        assert_eq!(roles(tool, &["Does.", "@return a", "", "    code in the tag"]), [None, None, None, CODE]);
        // `@` inside code is no tag.
        assert_eq!(roles(tool, &["```", "@return a", "```", "", "    @param x"]), [CODE, CODE, CODE, None, CODE]);
        // The text after the head is the start of a part: four spaces before it are no code.
        assert_eq!(roles(tool, &["@param x", "", "    code"]), [None, None, CODE]);
        // The same lines in rustdoc, which has no tags, give a different second line.
        assert_eq!(rust(&["Does.", "@return a", "", "    code"]), [None, None, None, CODE]);
    }

    #[test]
    fn rustdoc_counts_spaces_and_tabs_when_it_removes_the_shared_indent() {
        // `unindent_doc_fragments` in `compiler/rustc_resolve/src/rustdoc.rs` counts `' '` and `'\t'`.
        // It removes the minimum.
        let mut rows = rows_of(&["    a", "", "    b"]);
        unindent_rustdoc(&mut rows);
        assert_eq!((rows[0].text.as_str(), rows[2].text.as_str()), ("a", "b"));
        // A no-break space leads the second row: `unindent_doc_fragments` counts it as no indent, so nothing goes.
        let mut rows = rows_of(&["  a", "\u{a0}\u{a0}b"]);
        unindent_rustdoc(&mut rows);
        assert_eq!((rows[0].text.as_str(), rows[1].text.as_str()), ("  a", "\u{a0}\u{a0}b"));
        // A tab counts as one character.
        let mut rows = rows_of(&["\ta", "    b"]);
        unindent_rustdoc(&mut rows);
        assert_eq!((rows[0].text.as_str(), rows[1].text.as_str()), ("a", "   b"));
    }
}
