// SPDX-License-Identifier: MIT
//! This module reads LDoc comments in Lua.
//!
//! The rules follow LDoc (`lunarmodules/ldoc`).
//! The files `ldoc/lang.lua` and `ldoc/parse.lua` decide which comments are doc comments and how they split into tags.
//! The file `ldoc/doc.lua` gives the kind of each tag, and `ldoc/markup.lua` renders the text.
//! LDoc renders its text as plain text unless the project sets a Markdown `format` in its `config.ld`.
//! Tersely knows that from the style `ldoc-markdown`, which follows `markdown.lua`, or `ldoc-commonmark`.

mod markdown_lua;

use std::sync::LazyLock;

use regex::Regex;

use crate::extract::comments::doc_formats::cmark::ldoc_roles;
use crate::extract::comments::doc_formats::inline::Edit;
use crate::extract::comments::doc_formats::{
    DocFormat, DocStyle, Edited, LuaDocStyle, Role, Row, head_place, mark_continuation,
};
use crate::extract::comments::extract::Language;
use crate::extract::text::Tags;

/// The `format` of the `config.ld` of the project, which decides what LDoc hands each text to.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Formatter {
    /// The format `plain`: LDoc shows the text as it is.
    Plain,
    /// The format `markdown`: `markdown.lua`.
    MarkdownLua,
    /// The format `commonmark`: a CommonMark library.
    Commonmark,
}

impl Formatter {
    fn of(style: DocStyle) -> Self {
        match style.lua_doc {
            LuaDocStyle::LDocMarkdown => Self::MarkdownLua,
            LuaDocStyle::LDocCommonmark => Self::Commonmark,
            LuaDocStyle::LuaCats | LuaDocStyle::LDoc => Self::Plain,
        }
    }
}

/// What LDoc renders of the value of a tag sets where the prose of the tag starts.
#[derive(Clone, Copy)]
enum Shape {
    /// The whole value is text, as in `@return text`.
    Text,
    /// A name comes first and the text follows, as in `@param name text`.
    Named,
    /// A type and a name come first, as in `@tparam type name text`.
    TypedNamed,
    /// A type comes first and the text follows, as in `@treturn type text`.
    Typed,
    /// The whole value is code.
    Code,
    /// LDoc does not render the value: it keeps a name, a flag or a setting, or drops the tag.
    Hidden,
    /// LDoc renders the value, but the value is a version, a date, a name or a reference.
    /// Tersely reads such a value as markup in every format, because a value is no sentence.
    Value,
}

/// Returns how LDoc handles the value of the tag `name`.
fn shape_of(name: &str) -> Shape {
    match name {
        // The template `ldoc/html/ldoc_ltp.lua` shows these values through `M(...)`.
        // The function `doc.error_macro` in `ldoc/doc.lua` makes `@error` a `return` with a string type.
        "return" | "raise" | "error" | "description" | "summary" | "fixme" | "todo" | "warning" => Shape::Text,
        // The template `ldoc/html/ldoc_ltp.lua` shows these values through `M(...)` too, but they hold a name or a
        // version.
        "author" | "copyright" | "release" | "license" => Shape::Value,
        // The function `ldoc.tparam_alias` in `ldoc.lua` makes these `param` tags with a fixed type.
        // So a name comes first.
        "param" | "field" | "string" | "number" | "int" | "bool" | "func" | "tab" | "thread" => Shape::Named,
        // The alias in `ldoc.lua` has the modifier `type="$1"`, and `Item.check_tag` in `ldoc/doc.lua` cuts the type.
        "tparam" | "tfield" => Shape::TypedNamed,
        "treturn" => Shape::Typed,
        // The table `known_tags` in `ldoc/doc.lua` makes `usage` a multi-line tag, and the template shows it as code.
        "usage" => Shape::Code,
        // The function `Item:set_tag` in `ldoc/doc.lua` keeps the identifier of an `id` or `T` tag and drops the rest.
        // A flag has no value, and an unknown tag only gets a warning.
        _ => Shape::Hidden,
    }
}

/// Matches a tag at the start of a comment line, with its optional modifiers.
/// This follows `luadoc_tag` and `luadoc_tag_mod_and_value` in `ldoc/parse.lua`: `^%s*@(%w+)` and the optional `[...]`.
static TAG_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::extract::compile_regex(r"\A[ \t\x0b\x0c\r]*@([A-Za-z0-9]+)(?:\[[^\]]*\])?"));

/// Finds the name of a param.
/// This follows `Item:split_param` in `ldoc/doc.lua`, which matches `%s*([%w_%.:]+)(.*)` with no `^`, so it skips junk.
static NAME_RE: LazyLock<Regex> = LazyLock::new(|| crate::extract::compile_regex(r"[ \t\x0b\x0c\r]*[A-Za-z0-9_.:]+"));

/// Finds the type before the name.
/// This follows `Item.check_tag` in `ldoc/doc.lua`, which matches `(%S+)(.*)`.
static WORD_RE: LazyLock<Regex> = LazyLock::new(|| crate::extract::compile_regex(r"\A\s*\S+"));

/// Finds a first line that LDoc does not take as a doc comment.
/// This follows `Lang:start_comment` and `end_comment_` of `Lua:_init` in `ldoc/lang.lua`: `[^%-]%-%-+[^-]*\n$`.
static END_COMMENT_RE: LazyLock<Regex> = LazyLock::new(|| crate::extract::compile_regex(r"[^-]--+[^-]*\n\z"));

/// Finds the end of the summary.
/// This follows `extract_tags` in `ldoc/parse.lua`, which matches `^(.-[%.?])(%s.+)`.
static SUMMARY_RE: LazyLock<Regex> = LazyLock::new(|| crate::extract::compile_regex(r"(?s)\A(.*?[.?])\s."));

/// Matches a reference as `resolve_inline_references` in `ldoc/markup.lua` does: `@{([^}]-)}`.
static REFERENCE_RE: LazyLock<Regex> = LazyLock::new(|| crate::extract::compile_regex(r"@\{([^}]*)\}"));

fn skip_blank(text: &str) -> usize {
    text.len() - text.trim_start_matches([' ', '\t']).len()
}

fn head_offset(shape: Shape, text: &str) -> usize {
    if matches!(shape, Shape::Text) {
        return skip_blank(text);
    }
    let mut offset = 0usize;
    if matches!(shape, Shape::TypedNamed | Shape::Typed) {
        let Some(found) = WORD_RE.find(text) else {
            return 0;
        };
        offset = found.end();
    }
    if matches!(shape, Shape::Named | Shape::TypedNamed) {
        let Some(found) = NAME_RE.find(&text[offset..]) else {
            return offset;
        };
        offset += found.end();
    }
    offset + skip_blank(&text[offset..])
}

/// This enum holds what a tag row asks of the reader.
#[derive(Clone, Copy)]
enum Tag {
    /// A tag of the project, which the reader leaves alone.
    Project,
    Shape(Shape),
}

/// These tags make the item a module, whose text `markdown_processor` hands to `process_multiline_markdown`.
/// The table `known_tags._project_level` in `ldoc/doc.lua` lists them.
const PROJECT_LEVEL_TAGS: [&str; 7] = ["module", "script", "example", "topic", "submodule", "classmod", "file"];

/// A tag row of the comment.
struct Start {
    index: usize,
    tag: Tag,
    /// The byte index where the name and the modifiers of the tag end.
    end: usize,
    module: bool,
}

/// Returns the tag that opens `row`.
fn tag_match(index: usize, row: &Row, tags: &Tags) -> Option<Start> {
    if row.role.is_some() {
        return None;
    }
    let caps = TAG_RE.captures(&row.text)?;
    let name = caps.get(1)?.as_str();
    let end = caps.get(0)?.end();
    let tag = if tags.contains(name) { Tag::Project } else { Tag::Shape(shape_of(name)) };
    Some(Start { index, tag, end, module: PROJECT_LEVEL_TAGS.contains(&name) })
}

/// The text that LDoc hands to a formatter keeps the space after the dashes, which the rows have lost.
/// A row without text is an empty line.
/// `cleanup` of `markdown.lua` empties a line of spaces only between two newlines.
/// So a space on the first or the last row stays a text line.
fn padded(text: &str) -> String {
    if text.is_empty() { String::new() } else { [" ", text].concat() }
}

/// Returns the width of the indent of `line`, with a tab as four columns.
/// This follows `indent_line` in `ldoc/markup.lua`.
fn indent_width(line: &str) -> usize {
    line.replace('\t', "    ").len() - line.replace('\t', "    ").trim_start().len()
}

/// Finds the code that `process_multiline_markdown` in `ldoc/markup.lua` takes from the text of a module.
/// A line that opens with three backticks starts a fence that the next such line ends.
/// A line with an indent of four columns starts a block, which spans blank lines and indented lines.
/// A line `@lookup name` sets the context of the references.
fn multiline_roles(lines: &[&str]) -> Vec<Option<Role>> {
    let mut roles = vec![None; lines.len()];
    let mut index = 0;
    while index < lines.len() {
        let line = lines[index];
        if line
            .strip_prefix("@lookup")
            .is_some_and(|rest| rest.starts_with(char::is_whitespace) && !rest.trim().is_empty())
        {
            roles[index] = Some(Role::Markup);
            index += 1;
        } else if line.starts_with("```") {
            roles[index] = Some(Role::Code);
            index += 1;
            while index < lines.len() {
                roles[index] = Some(Role::Code);
                index += 1;
                if lines[index - 1].starts_with("```") {
                    break;
                }
            }
        } else if indent_width(line) >= 4 && !line.trim().is_empty() {
            while index < lines.len() && (indent_width(lines[index]) >= 4 || lines[index].trim().is_empty()) {
                if !lines[index].trim().is_empty() {
                    roles[index] = Some(Role::Code);
                }
                index += 1;
            }
        } else {
            index += 1;
        }
    }
    roles
}

/// Returns the role that the Markdown formatter of LDoc gives each line of one text.
/// `process_multiline_markdown` reads the text of a module first, and the formatter reads the rest.
fn formatter_roles(lines: &[&str], module: bool, formatter: Formatter) -> Vec<Option<Role>> {
    let roles = |lines: &[&str]| match formatter {
        Formatter::MarkdownLua => markdown_lua::roles(lines),
        Formatter::Plain | Formatter::Commonmark => ldoc_roles(lines),
    };
    if !module {
        return roles(lines);
    }
    let own = multiline_roles(lines);
    let rest: Vec<&str> = lines.iter().zip(&own).map(|(line, role)| if role.is_some() { "" } else { line }).collect();
    let mut roles = roles(&rest);
    for (role, found) in roles.iter_mut().zip(own) {
        if found.is_some() {
            *role = found;
        }
    }
    roles
}

/// Decides the rows of one text that LDoc shows through its formatter.
/// `first` replaces the text of the first row, which starts after the head of a tag.
fn read_markdown_part(rows: &mut [Row], first: Option<&str>, module: bool, tagged: bool, formatter: Formatter) {
    let texts: Vec<String> = rows
        .iter()
        .enumerate()
        .map(|(index, row)| {
            if index == 0
                && let Some(text) = first
            {
                text.to_string()
            } else {
                padded(&row.text)
            }
        })
        .collect();
    let lines: Vec<&str> = texts.iter().map(String::as_str).collect();
    for (index, role) in formatter_roles(&lines, module, formatter).into_iter().enumerate() {
        let row = &mut rows[index];
        if row.role.is_some() || row.blank() {
            continue;
        }
        match role {
            Some(Role::Code) if tagged => row.tag_code(),
            Some(Role::Code) => row.code(),
            Some(Role::Markup) if tagged => row.tag_markup(),
            Some(Role::Markup) => row.markup(),
            _ if tagged => row.tag_continuation(),
            _ if row.indent() > 0 => row.prose(),
            _ => {}
        }
    }
}

/// Finds the row where the description of the preamble starts.
/// `extract_tags` in `ldoc/parse.lua` cuts the summary at the first `.` or `?` that a blank follows, or else at the
/// first empty line.
fn description_start(rows: &[Row]) -> usize {
    let padded_rows: Vec<String> = rows.iter().map(|row| padded(&row.text)).collect();
    let text = padded_rows.join("\n");
    let at = SUMMARY_RE.captures(&text).and_then(|caps| caps.get(1)).map(|found| found.end());
    let Some(at) = at else {
        return rows.iter().position(Row::blank).map_or(rows.len(), |blank| blank + 1);
    };
    let mut offset = 0;
    for (index, row) in padded_rows.iter().enumerate() {
        offset += row.len() + 1;
        if at < offset {
            return if at + 1 == offset { index + 1 } else { index };
        }
    }
    rows.len()
}

/// Decides the rows before the first tag, which are the summary and the description.
fn read_preamble(rows: &mut [Row], module: bool, formatter: Formatter) {
    if formatter == Formatter::Plain {
        // `text_processor` in `ldoc/markup.lua` shows the whole text as it is.
        for row in rows.iter_mut().filter(|row| row.role.is_none() && !row.blank()) {
            row.prose();
        }
        return;
    }
    // `markdown_processor` formats the summary and the description each on its own.
    let split = description_start(rows);
    let (summary, description) = rows.split_at_mut(split);
    read_markdown_part(summary, None, module, false, formatter);
    read_markdown_part(description, None, module, false, formatter);
}

/// Classifies each row of an LDoc comment as prose, markup, or code.
/// In `parse_at_tags` of `ldoc/parse.lua`, a tag runs from its line to the line before the next tag.
fn read_ldoc(rows: &mut [Row], tags: &Tags, formatter: Formatter) {
    let starts: Vec<Start> = rows.iter().enumerate().filter_map(|(index, row)| tag_match(index, row, tags)).collect();
    let module = starts.iter().any(|start| start.module);
    let preamble_end = starts.first().map_or(rows.len(), |start| start.index);
    read_preamble(&mut rows[..preamble_end], module, formatter);
    for (position, start) in starts.iter().enumerate() {
        let Start { index, tag, end: tag_end, .. } = *start;
        let end = starts.get(position + 1).map_or(rows.len(), |next| next.index);
        let shape = match tag {
            Tag::Project => continue,
            Tag::Shape(shape) => shape,
        };
        match shape {
            Shape::Code => {
                if rows[index].text[tag_end..].trim().is_empty() {
                    rows[index].tag_markup();
                } else {
                    rows[index].tag_code();
                }
                for later in &mut rows[index + 1..end] {
                    later.code();
                }
            }
            Shape::Hidden | Shape::Value => {
                for hidden in &mut rows[index..end] {
                    hidden.tag_markup();
                }
            }
            _ => {
                let Some((last, column)) = head_place(rows, index, end, tag_end, |text| Some(head_offset(shape, text)))
                else {
                    rows[index].tag_markup();
                    continue;
                };
                for head in &mut rows[index..last] {
                    head.tag_markup();
                }
                rows[last].head_at(column);
                if formatter == Formatter::Plain {
                    mark_continuation(&mut rows[last + 1..end]);
                } else {
                    let first = rows[last].text[column..].to_string();
                    read_markdown_part(&mut rows[last..end], Some(&first), module, true, formatter);
                }
            }
        }
    }
}

/// Rewrites LDoc `@{name}` and `@{name|text}` cross references into Markdown spans or plain text.
/// In `resolve_inline_references` of `ldoc/markup.lua`, a name that starts with a backslash becomes `@{name}`.
/// A label after `%s*|` is the text of the link, and the name is its text otherwise.
pub(crate) fn clean_ldoc(text: &str, columns: &[Option<u32>]) -> Option<Edited> {
    let mut edit = Edit::new(text, columns);
    for caps in REFERENCE_RE.captures_iter(text) {
        let (Some(m), Some(inner)) = (caps.get(0), caps.get(1)) else {
            continue;
        };
        if inner.as_str().starts_with('\\') {
            edit.keep(inner.start());
            edit.drop(inner.start() + 1);
            continue;
        }
        if let Some(pipe) = inner.as_str().find('|') {
            let label = inner.start() + pipe + 1;
            edit.keep(m.start());
            edit.drop(label);
            edit.keep(inner.end());
            edit.drop(m.end());
        } else if !inner.as_str().is_empty() {
            edit.keep(m.start());
            edit.drop(m.start() + 1);
            edit.swap(m.start() + 1, "`");
            edit.swap(m.end() - 1, "`");
        }
    }
    edit.done()
}

/// Reports whether the block starts a comment that LDoc takes as a doc comment.
/// In `Lang:start_comment` of `ldoc/lang.lua`, the first line starts with `---` and does not match `end_comment_`.
/// The function `parse_file` in `ldoc/parse.lua` reads a run of comment lines as one comment, so the run starts here.
fn matches_block(lines: &[String], block: &[usize]) -> bool {
    let Some(index) = block.first().and_then(|&number| number.checked_sub(1)) else {
        return false;
    };
    let Some(first) = lines.get(index).map(|line| line.trim_start()) else {
        return false;
    };
    if !first.starts_with("---") || END_COMMENT_RE.is_match(&format!("{first}\n")) {
        return false;
    }
    !index.checked_sub(1).and_then(|before| lines.get(before)).is_some_and(|line| line.trim_start().starts_with("--"))
}

/// Reports whether a `--` line continues a Lua doc comment block opened with `---`.
pub(crate) fn joins(first: &str, marker: &str) -> bool {
    marker == "--" && first.starts_with("---")
}

/// Reports whether a line comment joins the comment that opened with `first`.
/// In `parse_file` of `ldoc/parse.lua`, every comment token that follows, with any run of dashes, belongs to it.
fn joins_run(first: &str, marker: &str) -> bool {
    first.starts_with("---") && marker.len() >= 2 && marker.bytes().all(|byte| byte == b'-')
}

fn is_ldoc(style: DocStyle) -> bool {
    matches!(style.lua_doc, LuaDocStyle::LDoc | LuaDocStyle::LDocMarkdown | LuaDocStyle::LDocCommonmark)
}

pub(crate) struct LDoc;

impl DocFormat for LDoc {
    fn languages(&self) -> &'static [Language] {
        &[Language::Lua]
    }

    fn markers(&self) -> &'static [&'static str] {
        &["--", "---", "----"]
    }

    fn matches(&self, style: DocStyle, lines: &[String], block: &[usize]) -> bool {
        is_ldoc(style) && matches_block(lines, block)
    }

    fn dedent(&self) -> bool {
        true
    }

    fn joins(&self, first: &str, marker: &str, style: DocStyle) -> bool {
        is_ldoc(style) && joins_run(first, marker)
    }

    fn read(&self, rows: &mut [Row], tags: &Tags, style: DocStyle) {
        read_ldoc(rows, tags, Formatter::of(style));
    }

    fn clean(&self, text: &str, columns: &[Option<u32>]) -> Option<Edited> {
        clean_ldoc(text, columns)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::extract::comments::classify::{Classified, classify, mark_code, own_code_lines};
    use crate::extract::comments::doc_formats::Role;
    use crate::extract::comments::doc_formats::testing::applied;
    use crate::extract::comments::extract::{comments_of, language_of};
    use crate::extract::document::places_of;

    fn row(number: usize, text: &str) -> Row {
        let cols = places_of(text, 0);
        Row::new(number, text.to_string(), cols, "--")
    }

    #[test]
    fn reads_ldoc_tags_usage_and_continuations() {
        let tags = Tags::default();
        let mut rows = vec![
            row(1, "Does a thing."),
            row(2, "@tparam[opt=1] string|int count The count of"),
            row(3, "the request."),
            row(4, "@usage"),
            row(5, "  local x = fetch('u')"),
            row(6, "@see other.thing"),
        ];
        read_ldoc(&mut rows, &tags, Formatter::Plain);

        assert_eq!(rows[0].role, Some(Role::Prose));
        assert_eq!(rows[1].role, Some(Role::Prose));
        assert_eq!(&rows[1].text[rows[1].start..], "The count of");
        assert!(rows[1].begin);
        assert!(rows[1].tagged);

        assert_eq!(rows[2].role, Some(Role::Prose));
        assert!(rows[2].tagged);

        assert_eq!(rows[3].role, Some(Role::Markup));
        assert_eq!(rows[4].role, Some(Role::Code));
        assert_eq!(rows[5].role, Some(Role::Markup));
    }

    #[test]
    fn cleans_ldoc_cross_references_with_unicode_columns() {
        let line = "See \u{03b1} @{other.thing} or @{other.thing|that \u{03b2} function}.";
        let cols = places_of(line, 0);
        let (cleaned, out_cols) = applied(clean_ldoc, line, &cols);
        assert_eq!(cleaned, "See \u{03b1} `other.thing` or that \u{03b2} function.");
        assert_eq!(out_cols.len(), cleaned.len());
    }

    #[test]
    fn matches_blocks_and_joins_three_dash_comments() {
        assert!(matches_block(&["--- Does it.".to_string()], &[1]));
        assert!(!matches_block(&["local x = 1 --- Inline.".to_string()], &[1]));
        assert!(joins("---", "--"));
        assert!(joins("----", "--"));
        assert!(!joins("--", "--"));
        assert!(!joins("---", "---"));
    }

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn read(text: &str, tags: &Tags, style: DocStyle) -> Result<Classified, Box<dyn std::error::Error>> {
        let mut comments = comments_of("a.lua", text).ok_or("missing comments")?;
        let lines: Vec<String> = text.lines().map(ToString::to_string).collect();
        let language = language_of("a.lua");
        let own = own_code_lines(&lines, &comments, language, style);
        mark_code(&mut comments, &own);
        Ok(classify(&lines, &comments, &BTreeSet::new(), tags, language, style))
    }

    fn prose_of(text: &str, tags: &Tags, style: DocStyle) -> Result<Vec<String>, Box<dyn std::error::Error>> {
        Ok(read(text, tags, style)?.segments.iter().map(|segment| segment.text().trim().to_string()).collect())
    }

    fn tags(line: &[&str], paragraph: &[&str]) -> Tags {
        Tags::new(line.iter().copied(), paragraph.iter().copied())
    }

    fn owned(items: &[&str]) -> Vec<String> {
        items.iter().map(ToString::to_string).collect()
    }

    fn ldoc_style() -> DocStyle {
        DocStyle { lua_doc: LuaDocStyle::LDoc, ..DocStyle::default() }
    }

    fn doc(body: &str) -> String {
        let mut out = String::from("--- Does a thing.\n--\n");
        for line in body.split('\n') {
            out.push_str(&["-- ", line, "\n"].concat());
        }
        out.push_str("function f() end\n");
        out
    }

    #[test]
    fn the_head_of_each_tag_is_not_prose_and_the_description_is() -> TestResult {
        let heads = [
            ("@param url ", "The URL of the request."),
            ("@param[opt] mode ", "The mode of the request."),
            ("@param opts.name ", "The name."),
            ("@tparam string url ", "The URL of the request."),
            ("@tparam[opt=1] string|int count ", "The count of the request."),
            ("@tparam {string,...} names ", "The names."),
            ("@string url ", "The URL of the request."),
            ("@int count ", "The count of the request."),
            ("@bool flag ", "Whether to go on."),
            ("@field size ", "The size."),
            ("@tfield number size ", "The size."),
            ("@return ", "The text of the response."),
            ("@treturn string ", "The text of the response."),
            ("@treturn[2] nil ", "If the request fails."),
            ("@raise ", "If the host is bad."),
            ("@todo ", "Do the thing."),
        ];
        for (head, description) in heads {
            let text = doc(&format!("{head}{description}"));
            assert_eq!(
                prose_of(&text, &Tags::default(), ldoc_style())?,
                owned(&["Does a thing.", description]),
                "{head}"
            );
        }
        Ok(())
    }

    #[test]
    fn the_text_of_a_tag_that_names_things_is_no_prose() -> TestResult {
        let text = doc("@see other.thing\n@module pl.thing\n@function fetch\n@local\n@classmod Thing\n@within Reading");
        assert_eq!(prose_of(&text, &Tags::default(), ldoc_style())?, owned(&["Does a thing."]));
        Ok(())
    }

    #[test]
    fn a_tag_goes_to_the_next_tag() -> TestResult {
        let text = doc("@tparam string url The URL of\nthe request.\n@return The text of\nthe response.");
        assert_eq!(
            prose_of(&text, &Tags::default(), ldoc_style())?,
            owned(&["Does a thing.", "The URL of\nthe request.", "The text of\nthe response."])
        );
        Ok(())
    }

    #[test]
    fn the_body_of_usage_is_code() -> TestResult {
        let text = doc("@usage\n  local x = fetch('u')\n    print(x)\n\n  x = nil\n@return The text.");
        assert_eq!(prose_of(&text, &Tags::default(), ldoc_style())?, owned(&["Does a thing.", "The text."]));
        let text = doc("@usage copy(list(ls)) is equal to ls\n@usage copy(list {1,2,3}) == List{1,2,3}");
        assert_eq!(prose_of(&text, &Tags::default(), ldoc_style())?, owned(&["Does a thing."]));
        Ok(())
    }

    #[test]
    fn a_comment_of_two_dashes_is_read_as_a_comment() -> TestResult {
        let text = "-- It does more.\n-- @tparam string url The URL.\nfunction f() end\n";
        assert_eq!(
            prose_of(text, &Tags::default(), ldoc_style())?,
            owned(&["It does more.\n@tparam string url The URL."])
        );
        Ok(())
    }

    #[test]
    fn ldoc_reads_plain_text_so_a_fence_is_no_code() -> TestResult {
        let text = "--- Does it.\n--\n-- ```lua\n-- f(1)\n-- ```\n--\n-- Then it ends.\nfunction f() end\n";
        assert_eq!(
            prose_of(text, &Tags::default(), ldoc_style())?,
            owned(&["Does it.\n\n```lua\nf(1)\n```\n\nThen it ends."])
        );
        Ok(())
    }

    #[test]
    fn the_tags_of_the_project_stay_on_top_of_the_format() -> TestResult {
        let text = doc("@contract x > 0\n@guide The guide.\n@tparam string url The URL.");
        let project = tags(&["contract"], &["guide"]);
        assert_eq!(prose_of(&text, &project, ldoc_style())?, owned(&["Does a thing.", "The guide.", "The URL."]));
        let project = tags(&["param"], &[]);
        assert_eq!(prose_of(&doc("@param url The URL."), &project, ldoc_style())?, owned(&["Does a thing."]));
        Ok(())
    }

    fn lines_of(text: &str) -> Vec<String> {
        text.lines().map(ToString::to_string).collect()
    }

    #[test]
    fn the_whole_value_of_a_tag_that_ldoc_does_not_render_is_no_prose() -> TestResult {
        // The function `Item:set_tag` in `ldoc/doc.lua` keeps the identifier of an `id` tag and drops the rest.
        // So it drops the lines after `@module` and `@see` up to the next tag, and an unknown tag gets a warning.
        let text =
            doc("@module pl.thing\nMore about it.\n@see a,\nb\n@unknown Some text.\nMore text.\n@return The value.");
        assert_eq!(prose_of(&text, &Tags::default(), ldoc_style())?, owned(&["Does a thing.", "The value."]));
        Ok(())
    }

    #[test]
    fn the_text_of_the_tags_that_ldoc_shows_is_prose_unless_it_is_a_value() -> TestResult {
        // The template `ldoc/html/ldoc_ltp.lua` shows `@author`, `@copyright`, `@release` and `@license` with `M(...)`.
        // Their values are names and versions, so Tersely reads them as markup.
        // The function `doc.error_macro` in `ldoc/doc.lua` makes `@error` a `return`.
        let text = doc("@author Jane Doe\n@copyright 2020 Jane\n@license MIT\n@release 1.2\n@error If it fails.");
        assert_eq!(prose_of(&text, &Tags::default(), ldoc_style())?, owned(&["Does a thing.", "If it fails."]));
        Ok(())
    }

    #[test]
    fn a_tag_is_a_name_of_letters_and_digits_at_the_start_of_a_line() -> TestResult {
        // The pattern `luadoc_tag` in `ldoc/parse.lua` is `^%s*@(%w+)`.
        // So `@see_also` is `@see` with the rest `_also`, and `@{ref}` is no tag.
        let text = doc("@{other} is a reference.\n@see_also text\n@param[opt]x The x.");
        assert_eq!(
            prose_of(&text, &Tags::default(), ldoc_style())?,
            owned(&["Does a thing.\n\n`other` is a reference.", "The x."])
        );
        Ok(())
    }

    #[test]
    fn a_param_name_is_found_as_ldoc_finds_it() {
        // The pattern of `Item:split_param` in `ldoc/doc.lua` is `%s*([%w_%.:]+)(.*)`, which has no `^`.
        assert_eq!(head_offset(Shape::Named, " -x desc"), 4);
        assert_eq!(head_offset(Shape::Named, " opts.name desc"), 11);
        assert_eq!(head_offset(Shape::Named, " ... more"), 5);
        assert_eq!(head_offset(Shape::TypedNamed, " string|int  n desc"), 15);
    }

    #[test]
    fn a_comment_of_dashes_starts_a_doc_comment_by_the_rule_of_lang_lua() {
        // The function `Lang:start_comment` in `ldoc/lang.lua` matches `^%-%-%-+`.
        // Its `end_comment_` (`[^%-]%-%-+[^-]*\n$`) excludes `--- text ---` and a first line with a later `--`.
        let cases = [
            ("--- Does it.", true),
            ("---- Does it.", true),
            ("-----------", true),
            ("  --- Does it.", true),
            ("--- Does it - well.", true),
            ("--- Does it ---", false),
            ("--- Does it. -- why", false),
            ("--- @param x -- the x", false),
            ("-- Does it.", false),
            ("local x = 1 --- Inline.", false),
        ];
        for (line, expected) in cases {
            assert_eq!(matches_block(&[line.to_string()], &[1]), expected, "{line}");
        }
        // The function `parse_file` in `ldoc/parse.lua` reads the run of comment lines as one comment.
        // The first line decides.
        let lines = lines_of("-- Note.\n--- Does it.\nfunction f() end");
        assert!(!matches_block(&lines, &[2]));
        let lines = lines_of("x = 1\n\n--- Does it.\nfunction f() end");
        assert!(matches_block(&lines, &[3]));
    }

    #[test]
    fn a_banner_line_opens_a_doc_comment() -> TestResult {
        // The function `Lang:empty_comment` in `ldoc/lang.lua` takes a line of only dashes as an empty start.
        let text = "---------\n-- Does it.\n-- @param x The x.\nfunction f(x) end\n";
        assert_eq!(prose_of(text, &Tags::default(), ldoc_style())?, owned(&["Does it.", "The x."]));
        Ok(())
    }

    #[test]
    fn a_run_of_comments_with_any_dashes_is_one_doc_comment() -> TestResult {
        // The loop `while t == 'comment'` in `parse_file` of `ldoc/parse.lua` gathers each comment token.
        // The function `Lang:trim_comment` in `ldoc/lang.lua` strips `^%-%-+` from each.
        let text = "--- Does it.\n---- It does more.\n-- @param x The x.\n--- @return The y.\nfunction f(x) end\n";
        assert_eq!(
            prose_of(text, &Tags::default(), ldoc_style())?,
            owned(&["Does it.\nIt does more.", "The x.", "The y."])
        );
        Ok(())
    }

    #[test]
    fn a_first_line_that_ldoc_does_not_take_makes_the_whole_run_a_comment() -> TestResult {
        let text = "--- Does it. -- why\n-- @param x The x.\nfunction f(x) end\n";
        assert_eq!(prose_of(text, &Tags::default(), ldoc_style())?, owned(&["Does it. -- why\n@param x The x."]));
        let text = "-- Note.\n--- Does it.\n-- @param x The x.\nfunction f(x) end\n";
        assert!(prose_of(text, &Tags::default(), ldoc_style())?.iter().any(|item| item.contains("@param x The x.")));
        Ok(())
    }

    #[test]
    fn a_reference_is_read_as_ldoc_reads_it() {
        // The function `resolve_inline_references` in `ldoc/markup.lua` matches `@{([^}]-)}`.
        // It reads a label after `%s*|`, and it shows `@{\name}` as `@{name}`.
        let cases = [
            ("See @{some thing} now.", "See `some thing` now."),
            ("See @{a.b | the label} now.", "See  the label now."),
            ("See @{\\a.b} now.", "See @{a.b} now."),
            ("See @{} now.", "See @{} now."),
            ("See @{a} and @{b|c}.", "See `a` and c."),
        ];
        for (line, expected) in cases {
            let cols = places_of(line, 0);
            let (cleaned, out_cols) = applied(clean_ldoc, line, &cols);
            assert_eq!(cleaned, expected, "{line}");
            assert_eq!(out_cols.len(), cleaned.len(), "{line}");
        }
    }

    fn markdown_style() -> DocStyle {
        DocStyle { lua_doc: LuaDocStyle::LDocMarkdown, ..DocStyle::default() }
    }

    #[test]
    fn the_text_of_a_plain_project_is_prose_whatever_its_indent() -> TestResult {
        // The function `text_processor` in `ldoc/markup.lua` shows the text as it is, so an indented line is text.
        let text = "--- Does it.\n--\n--     indented()\n-- @return The text.\nfunction f() end\n";
        assert_eq!(prose_of(text, &Tags::default(), ldoc_style())?, owned(&["Does it.\n\nindented()", "The text."]));
        Ok(())
    }

    fn commonmark_style() -> DocStyle {
        DocStyle { lua_doc: LuaDocStyle::LDocCommonmark, ..DocStyle::default() }
    }

    #[test]
    fn a_markdown_project_reads_code_in_the_description() -> TestResult {
        // The function `markdown_processor` in `ldoc/markup.lua` hands the description to the formatter.
        // LDoc keeps the space after the dashes, so four columns after `--` is an indented block.
        let text = "--- Does it.\n--\n--    indented()\n--\n-- Then it ends.\n-- @usage f()\nfunction f() end\n";
        for style in [markdown_style(), commonmark_style()] {
            assert_eq!(prose_of(text, &Tags::default(), style)?, owned(&["Does it.", "Then it ends."]));
        }
        Ok(())
    }

    #[test]
    fn markdown_lua_reads_no_fence_as_code_and_commonmark_does() -> TestResult {
        // `markdown.lua` has no fenced block, so the lines of a fence are text.
        // The `cmark` binding that `format = 'commonmark'` uses reads a fence as code.
        let text = "--- Does it.\n--\n-- ```lua\n-- f(1)\n-- ```\n--\n-- Then it ends.\nfunction f() end\n";
        assert_eq!(
            prose_of(text, &Tags::default(), markdown_style())?,
            owned(&["Does it.\n\n```lua\nf(1)\n```\n\nThen it ends."])
        );
        assert_eq!(prose_of(text, &Tags::default(), commonmark_style())?, owned(&["Does it.", "Then it ends."]));
        Ok(())
    }

    #[test]
    fn a_markdown_project_reads_the_text_of_a_tag_as_markdown() -> TestResult {
        // The text of `@param` and `@return` goes to the formatter on its own.
        let text = doc("@param x The x:\n\n    f(x)\n\nThe end.\n@return The text.");
        for style in [markdown_style(), commonmark_style()] {
            assert_eq!(
                prose_of(&text, &Tags::default(), style)?,
                owned(&["Does a thing.", "The x:", "The end.", "The text."])
            );
        }
        let text = doc("@param x The x:\n\n```\nf(x)\n```\n\nThe end.\n@return The text.");
        assert_eq!(
            prose_of(&text, &Tags::default(), markdown_style())?,
            owned(&["Does a thing.", "The x:\n\n```\nf(x)\n```\n\nThe end.", "The text."])
        );
        assert_eq!(
            prose_of(&text, &Tags::default(), commonmark_style())?,
            owned(&["Does a thing.", "The x:", "The end.", "The text."])
        );
        Ok(())
    }

    #[test]
    fn a_module_takes_a_block_at_four_columns_even_after_a_paragraph() -> TestResult {
        // The function `process_multiline_markdown` in `ldoc/markup.lua` starts a block at any line with four columns.
        // A function goes to the formatter, where `markdown.lua` reads the line as code, and CommonMark as a
        // continuation of the paragraph.
        let module = "--- Does it\n--    indented()\n-- @module m\n";
        for style in [markdown_style(), commonmark_style()] {
            assert_eq!(prose_of(module, &Tags::default(), style)?, owned(&["Does it"]));
        }
        let function = "--- Does it\n--    indented()\nfunction f() end\n";
        assert_eq!(prose_of(function, &Tags::default(), markdown_style())?, owned(&["Does it"]));
        assert_eq!(prose_of(function, &Tags::default(), commonmark_style())?, owned(&["Does it\n   indented()"]));
        Ok(())
    }

    #[test]
    fn the_roles_of_a_module_follow_the_multiline_pass() {
        let lines = ["```lua", "f()", "```", "text", "\tcode", "", "    more", "text", "@lookup pl"];
        assert_eq!(
            multiline_roles(&lines),
            [
                Some(Role::Code),
                Some(Role::Code),
                Some(Role::Code),
                None,
                Some(Role::Code),
                None,
                Some(Role::Code),
                None,
                Some(Role::Markup)
            ]
        );
    }

    #[test]
    fn the_summary_ends_where_extract_tags_ends_it() {
        // The function `extract_tags` in `ldoc/parse.lua` matches `^(.-[%.?])(%s.+)`, or else cuts at an empty line.
        let rows = |texts: &[&str]| -> Vec<Row> {
            texts.iter().enumerate().map(|(number, text)| row(number + 1, text)).collect()
        };
        assert_eq!(description_start(&rows(&["Does it.", "More."])), 1);
        assert_eq!(description_start(&rows(&["Does it. More.", "More."])), 0);
        assert_eq!(description_start(&rows(&["Does it", "", "More"])), 2);
        assert_eq!(description_start(&rows(&["Does it", "more"])), 2);
    }
}
