// SPDX-License-Identifier: MIT
//! This module gives each row of a Markdown doc comment the role that the Markdown parser of its doc tool gives it.
//!
//! The tool parses the text of the comment as CommonMark, and `pulldown-cmark` is the parser of rustdoc.
//! The parsers of the other tools aim at CommonMark too, and the `Tool` comments name where they differ.
//! `comrak`, a port of cmark-gfm, reads the text for Swift `DocC`, which parses with cmark-gfm.
//! Each parser tells which rows hold code and which hold a link reference definition.
//! One mapping turns that into roles.
//! The rows of tags, callouts, and commands belong to the readers of the formats, which call this module for the body.

use std::ops::{Range, RangeInclusive};

use comrak::nodes::{ListType, Node, NodeValue};
use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag};

use crate::extract::comments::doc_formats::dart::{BODY_END_RE, BODY_START_RE, TEMPLATE_RE};
use crate::extract::comments::doc_formats::{Role, Row};
use crate::extract::text::{DocTag, match_tag};

/// This enum names the doc tool whose Markdown parser the roles follow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tool {
    /// The tool is rustdoc.
    /// `main_body_opts` in `compiler/rustc_resolve/src/rustdoc.rs` sets the options of its parse.
    Rustdoc,
    /// The tool is Swift `DocC`, which parses with cmark-gfm.
    /// `parseString` in `Sources/Markdown/Parser/CommonMarkConverter.swift` of swift-markdown sets the options.
    /// `comrak` reads this tool, because it follows cmark-gfm where `pulldown-cmark` follows the spec.
    /// The two differ in four forms.
    /// A line of four columns of indent follows a table, and a table ends a paragraph that opens with a definition.
    /// A label has a second definition, and a `---` line comes between two definitions.
    Swift,
    /// The tool is Javadoc with Markdown comments (JEP 467).
    /// JEP 467 reads the block tags apart from the body, and a Markdown parser reads the rest.
    JavadocMarkdown,
    /// The tool is dartdoc, which parses with `package:markdown` 7.3.1.
    /// `MarkdownDocument` in `lib/src/markdown_processor.dart` of dartdoc sets the block syntaxes.
    /// `stripCommentDelimiters` in `lib/src/utils.dart` removes `/// ` or `///` from each line and trims the text.
    /// `_toolRegExp`, `_htmlRegExp` and `_templateRegExp` in `lib/src/model/documentation_comment.dart` replace the
    /// `{@tool}` and `{@inject-html}` blocks with generated text, and the template directives go.
    /// The `{@macro}` and `{@youtube}` directives expand to text that the rows do not hold, so their rows stay.
    ///
    /// `package:markdown` marks both lines when a label has two link reference definitions (spec examples 204 and 544).
    /// `pulldown-cmark` lists only the first definition of a label, so the second line has no role.
    /// The roles of code agree on all 652 spec examples.
    Dartdoc,
    /// The tool is KDoc, which Dokka reads with the Markdown parser of `JetBrains`.
    /// That is `markdown-jvm` 0.7.10, and `parseStringToDocNode` in `MarkdownParser.kt` of Dokka sets the GFM flavor.
    /// `KDocParser` and `KDocLexer` of the Kotlin compiler cut the comment into the default section and the block tags.
    /// `KDocTag.getContent` removes the asterisks and the name of the tag and of its subject.
    ///
    /// `markdown-jvm` differs from the spec, and so from `pulldown-cmark`, in spec examples 146, 307 and 313.
    /// Those are a fence whose info string holds backticks, and two nested lists.
    /// It also differs in the link reference definitions of examples 195, 201, 204, 216 and 544.
    /// `KDocTag.getContent` counts the indent from the asterisk and trims the indent of a text line of less than four
    /// columns.
    /// It drops the indent of a line with no asterisk.
    /// The rows have lost one space after the asterisk and the indent that all rows share, so they hold none of this.
    Kdoc,
    /// The tool is LDoc with `format = 'commonmark'` in its `config.ld`, which is the style `ldoc-commonmark`.
    /// `get_formatter` in `ldoc/markup.lua` renders that format with the `cmark` binding of `libcmark`.
    /// `markdown_processor` passes each text of the comment to the formatter on its own.
    /// The format `markdown` is no CommonMark, so `ldoc/markdown_lua.rs` ports `markdown.lua` for it.
    Ldoc,
    /// The tool is Scala 3 Scaladoc, which parses the body and each tag with flexmark.
    /// `mkMarkdownOptions` in `MarkdownParser.scala` starts from the CommonMark profile and adds the extensions.
    /// `WikiCodeBlockParser` makes `{{{` a fenced block, and the reader of Scaladoc takes those rows before the parse.
    Scaladoc,
    /// The tool is `markdown-it`.
    /// JSDoc reads with it in its `markdown` plugin, and `TypeDoc` reads with it in its default theme.
    /// `getParseFunction` in `lib/jsdoc/util/markdown.js` of JSDoc passes `html: true`.
    /// `setupParser` in `src/lib/output/themes/MarkedPlugin.tsx` of `TypeDoc` passes `html: true` and `linkify: true`.
    /// The `default` preset of `markdown-it` has CommonMark, tables and strikethrough, and it has no task list.
    /// `linkify` and `html` change no block, so the roles of code agree with CommonMark.
    MarkdownIt,
    /// The tool is LuaLS, which gives the description to the client as Markdown and has no Markdown parser.
    /// `normalizeComment` in `script/core/hover/description.lua` cuts one dash from each line.
    LuaLs,
    /// The tool is YARD with a CommonMark provider, which `--markup-provider` names.
    /// `MARKUP_PROVIDERS` in `markup_helper.rb` of YARD 0.9.46 lists `commonmarker` and `kramdown` for `markdown`.
    /// YARD reads the text with its own `HybridMarkdown` unless the project names a provider, and `yard/hybrid.rs`
    /// follows that formatter.
    /// `html_markup_markdown` in `html_helper.rb` calls `commonmarker` with the extension `table`.
    /// So this tool has the tables of GFM, and `pulldown-cmark` reads the blocks as CommonMark does.
    Yard,
    /// The tool is Doxygen, which reads Markdown in its comments.
    /// The page Markdown support of the manual of Doxygen lists these blocks.
    /// They are tables, fenced and indented code blocks, headings, lists, link definitions and task lists.
    Doxygen,
}

impl Tool {
    /// Returns the extensions that the tool enables.
    /// Smart punctuation changes no line, so no tool sets it here.
    pub(crate) fn options(self) -> Options {
        match self {
            // `main_body_opts` enables tables, footnotes, strikethrough, task lists and smart punctuation.
            // `mkMarkdownOptions` in `MarkdownParser.scala` of Scala 3 Scaladoc adds the same four.
            // Its other extensions (autolinks, anchors, emoji, wiki links, front matter) change no code row.
            Self::Rustdoc | Self::Scaladoc => {
                Options::ENABLE_TABLES
                    | Options::ENABLE_FOOTNOTES
                    | Options::ENABLE_STRIKETHROUGH
                    | Options::ENABLE_TASKLISTS
            }
            // `GFMFlavourDescriptor` of `markdown-jvm` adds tables, strikethrough, autolinks and task list items.
            // The Doxygen manual lists tables, strikethrough and task lists.
            Self::Kdoc | Self::Doxygen => {
                Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS
            }
            // JEP 467 says that simple GFM pipe tables are supported.
            // The manual of LDoc names the table syntax of discount.
            Self::JavadocMarkdown | Self::Ldoc | Self::Yard => Options::ENABLE_TABLES,
            // The `default` preset of `markdown-it` enables `table` and `strikethrough`.
            Self::MarkdownIt => Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH,
            // `MarkdownDocument` of dartdoc adds `TableSyntax` and `AlertBlockSyntax` to the block syntaxes.
            // `AlertBlockSyntax` reads the quote tags of GFM.
            // The strikethrough and autolink syntaxes of dartdoc are inline, and they change no line.
            Self::Dartdoc => Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_GFM,
            // LuaLS names no extension, so the parse is plain CommonMark.
            Self::LuaLs => Options::empty(),
            Self::Swift => unreachable!("`comrak` reads Swift: see `comrak_options`"),
        }
    }

    /// Returns the options of `comrak` for the tool that it reads.
    /// `parseString` attaches the cmark-gfm extensions `table`, `strikethrough` and `tasklist`, and sets `smart`.
    /// It sets `CMARK_OPT_TABLE_SPANS`, which changes the attributes of a cell and no row.
    /// It attaches no `autolink` and no `tagfilter`, and `comrak` leaves the other extensions off.
    fn comrak_options() -> comrak::Options<'static> {
        let mut options = comrak::Options::default();
        options.extension.table = true;
        options.extension.strikethrough = true;
        options.extension.tasklist = true;
        options.parse.smart = true;
        options
    }

    /// Reports whether the tool separates a block tag, a line that opens with `@`, before the parse.
    /// Javadoc separates the tags, and the Markdown parser reads each part.
    /// `KDocParser` of the Kotlin compiler ends a tag at the next `@` that opens a line.
    /// Dokka parses each tag alone.
    fn splits_block_tags(self) -> bool {
        matches!(self, Self::JavadocMarkdown | Self::Kdoc)
    }

    /// Returns the rows that the steps of the tool before the parse keep.
    /// dartdoc runs the `{@tool}` blocks and sets the `{@inject-html}` blocks aside.
    /// The Markdown parser never sees their rows.
    fn kept_rows(self, rows: &[Row]) -> Vec<usize> {
        if self != Self::Dartdoc {
            return (0..rows.len()).collect();
        }
        let mut in_body = false;
        let mut kept = Vec::with_capacity(rows.len());
        for (index, row) in rows.iter().enumerate() {
            if in_body || BODY_START_RE.is_match(&row.text) {
                in_body = !BODY_END_RE.is_match(&row.text);
            } else if !TEMPLATE_RE.is_match(&row.text) {
                kept.push(index);
            }
        }
        kept
    }

    /// Returns the text that opens the part of a block tag, after the head of the tag.
    /// `KDocTag.getContent` omits the subject of a tag that needs one: the name after `@param` or `@throws`.
    fn tag_text(self, text: &str, tag: &DocTag<'_>) -> String {
        let rest = text[tag.end..].trim_start();
        let named = self == Self::Kdoc
            && !text[..tag.end].ends_with(']')
            && KDOC_SUBJECT_TAGS.iter().any(|name| name.eq_ignore_ascii_case(tag.name))
            && rest.starts_with(|ch: char| ch.is_alphabetic() || matches!(ch, '_' | '[' | '`'));
        if named { rest.split_once(char::is_whitespace).map_or("", |(_, text)| text.trim_start()) } else { rest }
            .to_string()
    }
}

/// These are the tags with `isReferenceRequired` in `KDocKnownTag.kt` of the Kotlin compiler.
const KDOC_SUBJECT_TAGS: [&str; 6] = ["throws", "exception", "param", "see", "property", "sample"];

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
    let kept = tool.kept_rows(rows);
    let mut texts: Vec<&str> = kept.iter().map(|&index| rows[index].text.as_str()).collect();
    if tool == Tool::Dartdoc
        && let Some(first) = rows.iter().position(|row| !row.blank())
        && let Some(at) = kept.iter().position(|&index| index == first)
    {
        // `stripCommentDelimiters` trims the whole text before the tools run, so the first row loses its indent.
        texts[at] = texts[at].trim_start();
    }
    let kept_roles = if tool.splits_block_tags() { roles_by_tags(&texts, tool) } else { roles_of(&texts, tool) };
    let mut roles = vec![None; rows.len()];
    for (&index, role) in kept.iter().zip(kept_roles) {
        roles[index] = role;
    }
    roles
}

/// Returns the roles of `texts` when the tool parses each block tag as a part of its own.
fn roles_by_tags(texts: &[&str], tool: Tool) -> Vec<Option<Role>> {
    let whole = roles_of(texts, tool);
    // A line that opens with `@` outside code starts a block tag, and the text of the tag is a part of its own.
    let starts: Vec<usize> = texts
        .iter()
        .enumerate()
        .filter(|(index, text)| {
            whole[*index] != Some(Role::Code) && match_tag(text).is_some_and(|tag| tag.sigil == '@')
        })
        .map(|(index, _)| index)
        .collect();
    let mut cuts = starts.clone();
    if cuts.first() != Some(&0) {
        cuts.insert(0, 0);
    }
    let mut roles = vec![None; texts.len()];
    for (k, &begin) in cuts.iter().enumerate() {
        let end = cuts.get(k + 1).copied().unwrap_or(texts.len());
        let mut part = texts[begin..end].to_vec();
        let tagged = starts.contains(&begin);
        // The head of the tag is no Markdown: the part starts at the text after the name of the tag.
        let head = if tagged { match_tag(texts[begin]).map(|tag| tool.tag_text(texts[begin], &tag)) } else { None };
        if let Some(head) = &head {
            part[0] = head;
        }
        roles[begin..end].copy_from_slice(&roles_of(&part, tool));
        if tagged {
            roles[begin] = None;
        }
    }
    roles
}

/// Returns the role of each line of `lines`, which one Markdown text of `tool` holds.
pub(crate) fn text_roles(lines: &[&str], tool: Tool) -> Vec<Option<Role>> {
    roles_of(lines, tool)
}

/// Returns the role of each line of one text that LDoc hands to its Markdown formatter.
pub(crate) fn ldoc_roles(lines: &[&str]) -> Vec<Option<Role>> {
    roles_of(lines, Tool::Ldoc)
}

/// Where the blocks of one Markdown text lie, as the lines (from 0) that a parser reports.
struct Blocks {
    /// The line span of each code block, and whether a fence opens it.
    code: Vec<(RangeInclusive<usize>, bool)>,
    /// The line span of each link reference definition.
    definitions: Vec<RangeInclusive<usize>>,
}

/// Parses `lines` as one Markdown text of `tool` and returns the role of each line.
/// `Blocks` is the one mapping from the blocks of a parser to roles, and `pulldown-cmark` and `comrak` both feed it.
fn roles_of(lines: &[&str], tool: Tool) -> Vec<Option<Role>> {
    let text = lines.join("\n");
    let blocks = if tool == Tool::Swift { comrak_blocks(lines, &text) } else { pulldown_blocks(lines, &text, tool) };
    let mut roles = vec![None; lines.len()];
    for (span, fenced) in blocks.code {
        // The range of a fence that its container ends can include the blank rows after its last line.
        let last = span.clone().rev().find(|&index| !lines[index].trim().is_empty()).unwrap_or(*span.start());
        for index in span.filter(|&index| index <= last) {
            // A blank row inside indented code is no code, as it was before: it ends no block and starts none.
            if fenced || !lines[index].trim().is_empty() {
                roles[index] = Some(Role::Code);
            }
        }
    }
    for span in blocks.definitions {
        for index in span {
            if roles[index].is_none() {
                roles[index] = Some(Role::Markup);
            }
        }
    }
    roles
}

/// Returns the byte where each of `lines` starts in the text that joins them with a newline.
fn line_starts(lines: &[&str]) -> Vec<usize> {
    let mut offset = 0;
    lines
        .iter()
        .map(|line| {
            let start = offset;
            offset += line.len() + 1;
            start
        })
        .collect()
}

/// Returns the blocks that `pulldown-cmark` finds in `text`, the lines of which are `lines`.
fn pulldown_blocks(lines: &[&str], text: &str, tool: Tool) -> Blocks {
    let starts = line_starts(lines);
    let line_of = |at: usize| starts.partition_point(|&start| start <= at).saturating_sub(1);
    let span_of = |range: &Range<usize>| line_of(range.start)..=line_of(range.end.saturating_sub(1).max(range.start));
    let mut blocks = Blocks { code: Vec::new(), definitions: Vec::new() };
    let mut parser = Parser::new_ext(text, tool.options()).into_offset_iter();
    for (event, range) in parser.by_ref() {
        if let Event::Start(Tag::CodeBlock(kind)) = event {
            blocks.code.push((span_of(&range), matches!(kind, CodeBlockKind::Fenced(_))));
        }
    }
    // `pulldown-cmark` lists a link reference definition by its label, and only the first of a label.
    blocks.definitions =
        parser.reference_definitions().iter().map(|(_, definition)| span_of(&definition.span)).collect();
    blocks
}

/// Returns the blocks that `comrak` finds in `text`, the lines of which are `lines`.
/// cmark-gfm takes a link reference definition out of the tree and keeps no source range for it.
/// The tree still holds each block that remains, with its lines.
/// So a definition is a line that no block holds, and that holds more than the markers of its containers.
fn comrak_blocks(lines: &[&str], text: &str) -> Blocks {
    let arena = comrak::Arena::new();
    let root = comrak::parse_document(&arena, text, &Tool::comrak_options());
    let mut blocks = Blocks { code: Vec::new(), definitions: Vec::new() };
    let mut held = vec![false; lines.len()];
    for node in root.descendants() {
        let data = node.data.borrow();
        let span = data.sourcepos.start.line.saturating_sub(1)..=data.sourcepos.end.line.saturating_sub(1);
        match &data.value {
            NodeValue::CodeBlock(code) => blocks.code.push((span.clone(), code.fenced)),
            NodeValue::Paragraph
            | NodeValue::Heading(_)
            | NodeValue::HtmlBlock(_)
            | NodeValue::ThematicBreak(_)
            | NodeValue::Table(_) => {}
            _ => continue,
        }
        for index in span {
            if let Some(slot) = held.get_mut(index) {
                *slot = true;
            }
        }
    }
    for (index, line) in lines.iter().enumerate() {
        if !held[index] && !after_markers(line).is_empty() {
            blocks.definitions.push(index..=index);
        }
    }
    blocks
}

/// Returns `line` without the markers of block quotes and list items that lead it, and without the blanks around them.
fn after_markers(line: &str) -> &str {
    let mut rest = line.trim_start();
    loop {
        let marker = if let Some(after) = rest.strip_prefix('>') {
            Some(after)
        } else if let Some(after) = rest.strip_prefix(['-', '+', '*']) {
            (after.is_empty() || after.starts_with([' ', '\t'])).then_some(after)
        } else {
            let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
            rest[digits..]
                .strip_prefix(['.', ')'])
                .filter(|after| digits > 0 && (after.is_empty() || after.starts_with([' ', '\t'])))
        };
        match marker {
            Some(after) => rest = after.trim_start(),
            None => return rest.trim_end(),
        }
    }
}

/// The kind of a block that `swift_marks` reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Paragraph,
    BlockQuote,
    /// A bullet list.
    Bullets,
    /// A list item, with or without a task marker.
    Item,
    /// Any other block, and each span of an inline.
    Other,
}

/// One step through the tree that `comrak` makes of the text of Swift.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Mark {
    Start(Kind),
    End(Kind),
    Text(String),
    SoftBreak,
    /// An inline that holds no text, such as code, a hard break and inline HTML.
    Other,
}

/// Returns the steps through the tree of `lines`, as Swift `DocC` parses them, each with its byte range in `text`.
/// A task list item opens with no marker, and the item holds the text after it.
pub(crate) fn swift_marks(lines: &[&str], text: &str) -> Vec<(Mark, Range<usize>)> {
    let starts = line_starts(lines);
    let arena = comrak::Arena::new();
    let root = comrak::parse_document(&arena, text, &Tool::comrak_options());
    let mut marks = Vec::new();
    push_children(root, &starts, text.len(), &mut marks);
    marks
}

/// Appends the steps of the children of `parent` to `marks`, in order.
fn push_children(parent: Node<'_>, starts: &[usize], limit: usize, marks: &mut Vec<(Mark, Range<usize>)>) {
    for node in parent.children() {
        let (value, pos) = {
            let data = node.data.borrow();
            (data.value.clone(), data.sourcepos)
        };
        let offset = |line: usize, column: usize| (starts[line.clamp(1, starts.len()) - 1] + column).min(limit);
        let range = offset(pos.start.line, pos.start.column.saturating_sub(1))..offset(pos.end.line, pos.end.column);
        let kind = match value {
            NodeValue::Text(literal) => {
                marks.push((Mark::Text(literal.into_owned()), range));
                continue;
            }
            NodeValue::SoftBreak => {
                marks.push((Mark::SoftBreak, range));
                continue;
            }
            NodeValue::LineBreak | NodeValue::Code(_) | NodeValue::HtmlInline(_) => {
                marks.push((Mark::Other, range));
                continue;
            }
            NodeValue::Paragraph => Kind::Paragraph,
            NodeValue::BlockQuote => Kind::BlockQuote,
            NodeValue::List(list) if list.list_type == ListType::Bullet => Kind::Bullets,
            NodeValue::Item(_) | NodeValue::TaskItem(_) => Kind::Item,
            _ => Kind::Other,
        };
        marks.push((Mark::Start(kind), range.clone()));
        push_children(node, starts, limit, marks);
        marks.push((Mark::End(kind), range));
    }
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
        if row.role.is_none() && crate::extract::comments::doc_formats::commonmark::indent_of(&row.text) > 0 {
            row.role = Some(Role::Prose);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extract::document::places_of;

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
    fn swift_follows_cmark_gfm_where_pulldown_cmark_differs() {
        let table = ["| a | b |", "|---|---|", "| 1 | 2 |", "      code"];
        assert_eq!(roles(Tool::Swift, &table), [None, None, None, CODE]);
        assert_eq!(roles(Tool::Rustdoc, &table), [None; 4]);
        // A table ends a paragraph that opens with a definition, and the definition stays text.
        let after_table = ["[a]: https://x", "| a | b |", "|---|---|"];
        assert_eq!(roles(Tool::Swift, &after_table), [None; 3]);
        assert_eq!(roles(Tool::Rustdoc, &after_table), [MARKUP, None, None]);
        // A second definition of a label is a definition too.
        let twice = ["[a]: https://x", "[a]: https://y"];
        assert_eq!(roles(Tool::Swift, &twice), [MARKUP; 2]);
        assert_eq!(roles(Tool::Rustdoc, &twice), [MARKUP, None]);
        // A `---` line is paragraph text after a definition, and the next definition continues the paragraph.
        let rule = ["[a]: https://x", "---", "[b]: https://y"];
        assert_eq!(roles(Tool::Swift, &rule), [MARKUP, None, None]);
        assert_eq!(roles(Tool::Rustdoc, &rule), [MARKUP, None, MARKUP]);
        // The definitions of a quote and of a list item are rows too, and the markers alone are not.
        assert_eq!(
            roles(Tool::Swift, &["> [a]: /u", ">", "- [b]: /v", "-", "  text"]),
            [MARKUP, None, MARKUP, None, None]
        );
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
        // `comrak` reads the tables of Swift: cmark-gfm ends a table at a line with four columns of indent.
        assert_eq!(roles(Tool::Swift, &["| a |", "|---|", "    c"]), [None, None, CODE]);
        assert_eq!(roles(Tool::Rustdoc, &["| a |", "|---|", "    c"]), [None, None, None]);
        assert_eq!(Tool::JavadocMarkdown.options(), Options::ENABLE_TABLES);
        // `MarkdownDocument` of dartdoc adds the table, strikethrough and alert syntaxes.
        assert_eq!(
            Tool::Dartdoc.options(),
            Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_GFM
        );
        // `GFMFlavourDescriptor` of `markdown-jvm` adds tables, strikethrough and task list items.
        assert_eq!(
            Tool::Kdoc.options(),
            Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS
        );
    }

    // The cases below are examples of the CommonMark spec.
    // A line-by-line classifier gives other roles than the parsers there.
    // Those are `package:markdown` 7.3.1 of dartdoc and `markdown-jvm` 0.7.10 of Dokka.
    // Both agree with `pulldown-cmark` there.

    #[test]
    fn dartdoc_and_dokka_read_the_block_structure_as_pulldown_cmark_does() {
        for tool in [Tool::Dartdoc, Tool::Kdoc] {
            // Spec example 115 puts code after a heading.
            assert_eq!(
                roles(tool, &["# Heading", "    foo", "Heading", "------", "    foo", "----"]),
                [None, CODE, None, None, CODE, None]
            );
            // Spec example 128 ends a fence in a quote with the quote.
            assert_eq!(roles(tool, &["> ```", "> aaa", "", "bbb"]), [CODE, CODE, None, None]);
            // Spec example 161 puts no fence in an HTML block.
            assert_eq!(roles(tool, &["<div></div>", "``` c", "int x = 33;", "```"]), [None, None, None, None]);
            // Spec example 252 counts the code in a quote from the quote marker.
            assert_eq!(roles(tool, &[">     code", "", ">    not code"]), [CODE, None, None]);
            // Spec example 254 counts the code in a list item from the content column of the item.
            assert_eq!(
                roles(
                    tool,
                    &[
                        "1.  A paragraph",
                        "    with two lines.",
                        "",
                        "        indented code",
                        "",
                        "    > A block quote."
                    ]
                ),
                [None, None, None, CODE, None, None]
            );
        }
    }

    #[test]
    fn dartdoc_trims_the_text_and_sets_the_tool_blocks_aside_before_the_parse() {
        let tool = Tool::Dartdoc;
        // `stripCommentDelimiters` in `lib/src/utils.dart` trims the whole text, so the first row has no indent.
        assert_eq!(roles(tool, &["    first", "", "    code"]), [None, None, CODE]);
        assert_eq!(roles(Tool::Kdoc, &["    first", "", "    code"]), [CODE, None, CODE]);
        // The Markdown parser never sees the rows of a `{@tool}` block (`_toolRegExp` in `documentation_comment.dart`).
        assert_eq!(
            roles(tool, &["{@tool snippet}", "```", "x", "{@end-tool}", "", "    code"]),
            [None, None, None, None, None, CODE]
        );
        assert_eq!(roles(tool, &["{@inject-html}", "<p>", "{@end-inject-html}", "[a]: b"]), [None, None, None, MARKUP]);
        // A `{@template}` directive alone on a row goes, so the row after it can start a definition.
        assert_eq!(roles(tool, &["{@template a}", "[a]: b", "{@endtemplate}"]), [None, MARKUP, None]);
        assert_eq!(roles(tool, &["text {@macro a}", "[a]: b"]), [None, None]);
    }

    #[test]
    fn dokka_parses_each_block_tag_after_its_subject() {
        // `KDocParser` ends a tag at the next `@` that opens a line.
        // `KDocTag.getContent` drops the subject of `@param`.
        let tool = Tool::Kdoc;
        assert_eq!(roles(tool, &["Does.", "@param x the x", "", "    code"]), [None, None, None, CODE]);
        assert_eq!(roles(tool, &["@param x ```", "code", "```"]), [None, CODE, CODE]);
        assert_eq!(roles(tool, &["@param[x] ```", "code", "```"]), [None, CODE, CODE]);
        // `@return` has no subject, so the text after it starts the part.
        assert_eq!(roles(tool, &["@return ```", "code", "```"]), [None, CODE, CODE]);
        assert_eq!(roles(tool, &["@return x ```", "code", "```"]), [None, None, CODE]);
        // `@` inside code is no tag.
        assert_eq!(roles(tool, &["```", "@param x", "```", "", "@return a"]), [CODE, CODE, CODE, None, None]);
    }

    #[test]
    fn javadoc_separates_a_block_tag_before_the_parse() {
        // JEP 467 separates the block tags from the body.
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
