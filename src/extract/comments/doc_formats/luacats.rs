// SPDX-License-Identifier: MIT
//! This module reads LuaCATS annotations (EmmyLua and LuaLS) in Lua.
//!
//! `buildLuaDoc` in `script/parser/luadoc.lua` of `LuaLS` reads a comment line as an annotation.
//! The text of such a line starts with `@` and a name after the first dash.
//! Any other line is a description.
//! The parser in `parse.rs` ports that file.
//! This module maps what the parser consumed to the roles of the rows.

mod parse;

use std::collections::BTreeMap;
use std::sync::LazyLock;

use regex::Regex;

use crate::extract::comments::doc_formats::cmark::{Tool, body_roles};
use crate::extract::comments::doc_formats::inline::Edit;
use crate::extract::comments::doc_formats::{DocFormat, DocStyle, Edited, LuaDocStyle, Role, Row};
use crate::extract::comments::extract::{Comment, Language};
use crate::extract::document::places_of;
use crate::extract::text::Tags;

/// Reports whether `docSwitch` in `script/parser/luadoc.lua` has a case for the annotation `name`.
fn known(name: &str) -> bool {
    matches!(
        name,
        "class"
            | "type"
            | "alias"
            | "param"
            | "return"
            | "field"
            | "generic"
            | "vararg"
            | "overload"
            | "deprecated"
            | "meta"
            | "version"
            | "see"
            | "diagnostic"
            | "module"
            | "async"
            | "nodiscard"
            | "as"
            | "cast"
            | "operator"
            | "source"
            | "enum"
            | "private"
            | "protected"
            | "public"
            | "package"
    )
}

/// The name that the reader of the project tags takes: `[A-Za-z_]\w*`, as `split_tag` takes it.
static ANNOTATION_RE: LazyLock<Regex> = LazyLock::new(|| crate::extract::compile_regex(r"\A\s*@([A-Za-z_]\w*)"));

static ANNOTATION_LINE_RE: LazyLock<Regex> = LazyLock::new(|| crate::extract::compile_regex(r"---\s*@"));

/// Decides the rows of the annotation at `index` and returns the rows that its parse consumed.
/// The text after the consumed end of a row is the tail comment that `buildLuaDoc` keeps, so it is prose.
/// When `buildLuaDoc` keeps no tail comment, `LuaLS` shows that text nowhere, and it is markup.
/// `shifts` holds the length of the char that leads the text of each row in `lines`.
fn read_annotation(
    rows: &mut [Row],
    lines: &[String],
    numbers: &[usize],
    index: usize,
) -> Option<(Vec<usize>, String)> {
    let parsed = parse::annotation(lines, numbers, index)?;
    if !parsed.ok && !rows[index].text.starts_with('@') {
        // `normalizeComment` drops a text that starts with `@` and shows the rest, so `--- @foo` is a description.
        return Some((Vec::new(), parsed.name));
    }
    if !parsed.ok || parsed.whole {
        rows[index].tag_markup();
        return Some((Vec::new(), parsed.name));
    }
    let mut touched = Vec::new();
    for (at, end) in parsed.ends.iter().enumerate() {
        let Some(end) = *end else {
            continue;
        };
        touched.push(at);
        if rows[at].blank() {
            continue;
        }
        let start = if parsed.values[at] {
            parse::value_tail_start(&lines[at], end)
        } else {
            parse::tail_start(&lines[at], end)
        };
        if start >= lines[at].len() || (parsed.dropped && !parsed.values[at]) {
            rows[at].tag_markup();
        } else {
            // The text of a line has one char in front of `rows[at].text`.
            rows[at].prose_from(start - 1, true);
        }
    }
    Some((touched, parsed.name))
}

/// Classifies each row of a LuaCATS comment block as prose, markup, or code.
fn read_luacats(rows: &mut [Row], tags: &Tags) {
    // `comment.text` in `script/parser/compile.lua` is the text after `--`: a dash of `---` is in it.
    // `source_text` keeps the text after the marker, so a `---` row needs the dash in front.
    let lines: Vec<String> =
        rows.iter().map(|row| if row.triple_dash { format!("-{}", row.text) } else { row.text.clone() }).collect();
    let numbers: Vec<usize> = rows.iter().map(|row| row.number).collect();
    let mut separators = Vec::new();
    let mut skipped = vec![false; rows.len()];
    for index in 0..rows.len() {
        if skipped[index] || rows[index].role.is_some() || rows[index].blank() {
            continue;
        }
        if !rows[index].triple_dash {
            continue;
        }
        let project_tag = ANNOTATION_RE
            .captures(&rows[index].text)
            .and_then(|caps| caps.get(1))
            .is_some_and(|name| tags.contains(name.as_str()));
        if project_tag {
            continue;
        }
        let Some((touched, name)) = read_annotation(rows, &lines, &numbers, index) else {
            continue;
        };
        for &at in &touched {
            skipped[at] = true;
        }
        if rows[index].role.is_none() {
            continue;
        }
        skipped[index] = true;
        // A line that `buildLuaDoc` makes a plain comment of, or that has no tail, adds nothing to the Markdown.
        // `markdown:string` in `script/provider/markdown.lua` starts a block around each line that begins with `@`.
        // The `@*param*` and `@*return*` lines of `getFunctionCommentMarkdown` are such lines.
        let has_tail = rows[index].role == Some(Role::Prose);
        if (matches!(name.as_str(), "param" | "return") && has_tail) || name == "overload" {
            separators.push(index);
        }
    }
    read_description(rows, &skipped, &separators);
}

/// Gives the rows of the description the roles of its Markdown.
/// `normalizeComment` in `script/core/hover/description.lua` removes one dash from each line and no more.
/// The text of a row has its space, because `source_text` cuts the marker only.
fn read_description(rows: &mut [Row], skipped: &[bool], separators: &[usize]) {
    let mut texts: Vec<Row> = Vec::new();
    let mut origin: Vec<usize> = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        let blank = row.blank() || separators.contains(&index);
        if skipped[index] && !separators.contains(&index) {
            continue;
        }
        if row.role.is_some() && !separators.contains(&index) {
            continue;
        }
        let text = if blank { String::new() } else { row.text.clone() };
        texts.push(Row::new(row.number, text, Vec::new(), "---"));
        origin.push(index);
    }
    let roles = body_roles(&texts, Tool::LuaLs);
    for (position, role) in roles.into_iter().enumerate() {
        let row = &mut rows[origin[position]];
        if row.role.is_some() || row.blank() {
            continue;
        }
        match role {
            Some(Role::Code) => row.code(),
            Some(Role::Markup) => row.markup(),
            _ => {
                if row.indent() > 0 {
                    row.prose_at(row.indent());
                }
            }
        }
    }
}

/// Reports whether a Lua comment block contains a recognized `---@annotation`.
fn matches_block(lines: &[String], block: &[usize]) -> bool {
    block.iter().any(|&number| {
        number
            .checked_sub(1)
            .and_then(|idx| lines.get(idx))
            .and_then(|line| ANNOTATION_LINE_RE.find(line))
            .and_then(|found| parse::tag_name(&lines[number - 1][found.end()..]))
            .is_some_and(|name| known(&name))
    })
}

pub(crate) struct LuaCats;

impl DocFormat for LuaCats {
    fn languages(&self) -> &'static [Language] {
        &[Language::Lua]
    }

    fn markers(&self) -> &'static [&'static str] {
        &["---", "----"]
    }

    fn matches(&self, style: DocStyle, lines: &[String], block: &[usize]) -> bool {
        style.lua_doc == LuaDocStyle::LuaCats && matches_block(lines, block)
    }

    fn joins(&self, first: &str, marker: &str, style: DocStyle) -> bool {
        style.lua_doc == LuaDocStyle::LuaCats && super::ldoc::joins(first, marker)
    }

    /// Reads the text of each row as `normalizeComment` in `script/core/hover/description.lua` does.
    /// The comment text of `compile.lua` is the source after `--`, and `normalizeComment` cuts one dash.
    /// So the text is the source after the marker with its space, and the Markdown counts the indent from it.
    fn source_text(
        &self,
        lines: &[String],
        comments: &BTreeMap<usize, Comment>,
        block: &[usize],
    ) -> Option<Vec<Edited>> {
        block
            .iter()
            .map(|&number| {
                let comment = comments.get(&number)?;
                if comment.after_code.is_some() {
                    return None;
                }
                let line = lines.get(number - 1)?;
                let stripped = line.trim_start();
                let start = line.len() - stripped.len() + comment.marker.len();
                stripped
                    .starts_with(&comment.marker)
                    .then(|| (line[start..].to_string(), places_of(&line[start..], start)))
            })
            .collect()
    }

    fn read(&self, rows: &mut [Row], tags: &Tags, _style: DocStyle) {
        read_luacats(rows, tags);
    }

    /// Removes the quotes of a tail comment that is one string, as `trimTailComment` does with `compile`.
    fn clean(&self, text: &str, columns: &[Option<u32>]) -> Option<Edited> {
        let (open, close) = parse::quoted_span(text)?;
        let mut edit = Edit::new(text, columns);
        edit.drop(open);
        edit.keep(text.trim_end().len() - close);
        edit.drop(text.trim_end().len());
        edit.done()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use super::*;
    use crate::extract::comments::classify::{Classified, NotProseReason, classify, mark_code, own_code_lines};
    use crate::extract::comments::doc_formats::reader_for;
    use crate::extract::comments::extract::{comments_of, language_of};
    use crate::extract::document::places_of;

    fn row(number: usize, text: &str, marker: &str) -> Row {
        let cols = places_of(text, 0);
        Row::new(number, text.to_string(), cols, marker)
    }

    #[test]
    fn reads_luacats_annotations_multiline_types_and_alias_values() {
        let tags = Tags::default();
        let mut rows = vec![
            row(1, "Does a thing.", "---"),
            row(2, "@param opts {", "---"),
            row(3, "  id: number,", "---"),
            row(4, "} The options.", "---"),
            row(5, "@return integer : Number of non-nil values", "---"),
            row(6, "@alias Mode", "---"),
            row(7, "| 'r' # The reading mode.", "---"),
            row(8, "| 'w'", "---"),
            row(9, "@see vim.fn.foo", "---"),
        ];
        read_luacats(&mut rows, &tags);

        assert_eq!(rows[0].role, None);
        assert_eq!(rows[1].role, Some(Role::Markup));
        assert_eq!(rows[2].role, Some(Role::Markup));
        // `buildLuaDoc` keeps no tail comment after a type of many lines, so `LuaLS` shows `The options.` nowhere.
        assert_eq!(rows[3].role, Some(Role::Markup));

        assert_eq!(rows[4].role, Some(Role::Prose));
        assert_eq!(&rows[4].text[rows[4].start..], ": Number of non-nil values");

        assert_eq!(rows[5].role, Some(Role::Markup));
        assert_eq!(rows[6].role, Some(Role::Prose));
        assert_eq!(&rows[6].text[rows[6].start..], "The reading mode.");
        assert_eq!(rows[7].role, Some(Role::Markup));
        assert_eq!(rows[8].role, Some(Role::Markup));
    }

    #[test]
    fn handles_fields_callbacks_unicode_names_and_code() {
        let tags = Tags::default();
        let mut rows = vec![
            row(1, "@param cb fun(x: integer, ...: any): (string, boolean) The callback.", "---"),
            row(2, "@field private count integer The count.", "---"),
            row(3, "@field private string", "---"),
            row(4, "@param \u{03b1}\u{03b2} integer The Greek count.", "---"),
            row(5, "", "---"),
            row(6, "```lua", "---"),
            row(7, "f(1)", "---"),
            row(8, "```", "---"),
        ];
        read_luacats(&mut rows, &tags);

        assert_eq!(rows[0].role, Some(Role::Prose));
        assert_eq!(&rows[0].text[rows[0].start..], "The callback.");

        assert_eq!(rows[1].role, Some(Role::Prose));
        assert_eq!(&rows[1].text[rows[1].start..], "The count.");

        assert_eq!(rows[2].role, Some(Role::Markup));

        assert_eq!(rows[3].role, Some(Role::Prose));
        assert_eq!(&rows[3].text[rows[3].start..], "The Greek count.");

        assert_eq!(rows[5].role, Some(Role::Code));
        assert_eq!(rows[6].role, Some(Role::Code));
        assert_eq!(rows[7].role, Some(Role::Code));
    }

    #[test]
    fn matches_luacats_blocks() {
        assert!(matches_block(&["---@param x number".to_string()], &[1]));
        assert!(matches_block(&["local x = 1 ---@type integer".to_string()], &[1]));
        assert!(matches_block(&["----@param x number".to_string()], &[1]));
        assert!(!matches_block(&["--@param x number".to_string()], &[1]));
        assert!(!matches_block(&["---@unknown x".to_string()], &[1]));
        assert!(!matches_block(&["--- Does it.".to_string()], &[1]));
    }

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn read(text: &str, tags: &Tags, style: DocStyle) -> Result<Classified, Box<dyn std::error::Error>> {
        read_file("a.lua", text, tags, style)
    }

    fn read_file(
        name: &str,
        text: &str,
        tags: &Tags,
        style: DocStyle,
    ) -> Result<Classified, Box<dyn std::error::Error>> {
        let mut comments = comments_of(name, text).ok_or("missing comments")?;
        let lines: Vec<String> = text.lines().map(ToString::to_string).collect();
        let language = language_of(name);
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
        let mut out = String::from("--- Does a thing.\n");
        for line in body.split('\n') {
            out.push_str(&["---", line, "\n"].concat());
        }
        out.push_str("local function f() end\n");
        out
    }

    #[test]
    fn the_head_of_each_annotation_is_not_prose_and_the_description_is() -> TestResult {
        let heads: [(&str, Option<&str>); 43] = [
            ("@param url string ", Some("The URL of the request.")),
            ("@param timeout? number ", Some("The time of the request.")),
            ("@param ... any ", Some("The rest.")),
            ("@param level string|nil ", Some("The level of the request.")),
            ("@param level string | nil ", Some("The level of the request.")),
            ("@param names table<string, integer> ", Some("The names.")),
            ("@param opts { id: number, tags: string[] } ", Some("The options.")),
            ("@param opts? {id:number}|nil ", Some("The options.")),
            ("@param cb fun(x: integer): string ", Some("The callback.")),
            ("@param cb fun(x: integer): string, boolean ", Some("The callback.")),
            ("@param cb fun(x: integer, ...: any): (string, boolean) ", Some("The callback.")),
            ("@param list integer[][] ", Some("The list.")),
            ("@param mode 'r'|'w' ", Some("The mode.")),
            ("@param key `T` ", Some("The key.")),
            ("@return string # ", Some("The text of the response.")),
            ("@return string text ", Some("The text of the response.")),
            ("@return integer count ", Some("The count of the response.")),
            ("@return string? text # ", Some("The text.")),
            ("@return integer count, string text ", Some("The count and the text.")),
            ("@field name string ", Some("The name of the thing.")),
            ("@field name? string ", Some("The name of the thing.")),
            ("@field private count integer ", Some("The count of the thing.")),
            ("@field private [3] integer ", Some("The count of the thing.")),
            ("@field [string] number ", Some("The value of the thing.")),
            ("@type table<string, integer> ", Some("The map.")),
            ("@type string, integer ", Some("The pair.")),
            ("@class Foo ", Some("The class.")),
            ("@class (exact) Foo : Bar, Baz<T> ", Some("The class.")),
            ("@class Foo<T> : Bar ", Some("The class.")),
            ("@alias Mode 'r'|'w' ", Some("The mode.")),
            ("@generic T : table, U ", Some("The types.")),
            ("@overload fun(a: integer): string ", Some("The overload.")),
            ("@deprecated ", Some("Use another function.")),
            ("@async ", Some("It waits.")),
            ("@nodiscard ", Some("Use the result.")),
            ("@private ", Some("Only the module uses it.")),
            ("@see vim.fn.foo", None),
            ("@source file:///a.lua:1:2", None),
            ("@diagnostic disable-next-line: unused", None),
            ("@meta mymod ", Some("The meta file.")),
            ("@enum Kind ", Some("The kinds.")),
            ("@cast x string", None),
            ("@version >5.1, JIT", None),
        ];
        for (head, description) in heads {
            let text = doc(&format!("{head}{}", description.unwrap_or("")));
            let mut expected = owned(&["Does a thing."]);
            expected.extend(description.map(ToString::to_string));
            assert_eq!(prose_of(&text, &Tags::default(), DocStyle::default())?, expected, "{head}");
        }
        Ok(())
    }

    #[test]
    fn a_line_of_three_dashes_alone_is_an_empty_line_of_the_doc_comment() -> TestResult {
        let text =
            "--- Does a thing.\n---\n--- It does more.\n---\n---@param url string The URL.\nfunction f(url) end\n";
        assert_eq!(
            prose_of(text, &Tags::default(), DocStyle::default())?,
            owned(&["Does a thing.\n\nIt does more.", "The URL."])
        );
        Ok(())
    }

    #[test]
    fn a_space_after_the_dashes_is_read_too() -> TestResult {
        let text =
            "--- Does a thing.\n--- @param url string The URL.\n--- @return string # The text.\nfunction f() end\n";
        assert_eq!(
            prose_of(text, &Tags::default(), DocStyle::default())?,
            owned(&["Does a thing.", "The URL.", "The text."])
        );
        Ok(())
    }

    #[test]
    fn the_values_of_an_alias_are_markup_and_their_comments_are_prose() -> TestResult {
        let text = doc("@alias Mode\n| 'r' # The reading mode.\n| 'w'\n| 'a' # The appending mode.");
        assert_eq!(
            prose_of(&text, &Tags::default(), DocStyle::default())?,
            owned(&["Does a thing.", "The reading mode.", "The appending mode."])
        );
        Ok(())
    }

    #[test]
    fn a_line_of_pipes_in_a_description_is_no_value() -> TestResult {
        let text = "--- Does a thing.\n--- | a | b |\nfunction f() end\n";
        assert_eq!(prose_of(text, &Tags::default(), DocStyle::default())?, owned(&["Does a thing.\n| a | b |"]));
        Ok(())
    }

    #[test]
    fn an_annotation_after_code_is_read() -> TestResult {
        let text = "local x = 1 ---@type integer The count.\nlocal y = 2 ---@param z string\n";
        let classified = read(text, &Tags::default(), DocStyle::default())?;
        let prose: Vec<String> = classified.segments.iter().map(|segment| segment.text().trim().to_string()).collect();
        assert_eq!(prose, owned(&["The count."]));
        assert_eq!(classified.not_prose, BTreeMap::from([(2, NotProseReason::Markup)]));
        Ok(())
    }

    #[test]
    fn an_annotation_below_a_comment_of_two_dashes_is_read() -> TestResult {
        let text = "-- It does more.\n---@param url string The URL.\nfunction f(url) end\n";
        assert_eq!(prose_of(text, &Tags::default(), DocStyle::default())?, owned(&["It does more.", "The URL."]));
        Ok(())
    }

    #[test]
    fn an_unknown_annotation_is_a_line_tag() -> TestResult {
        let text = doc("@custom value here\n@param url string The URL.");
        assert_eq!(prose_of(&text, &Tags::default(), DocStyle::default())?, owned(&["Does a thing.", "The URL."]));
        Ok(())
    }

    #[test]
    fn the_code_of_markdown_in_a_description_is_code() -> TestResult {
        let text = "--- Does it.\n---@param x number\n---\n--- ```lua\n--- f(1)\n--- ```\n---\n---     g(2)\n---\n\
                    --- Then it ends.\nfunction f() end\n";
        assert_eq!(prose_of(text, &Tags::default(), DocStyle::default())?, owned(&["Does it.", "Then it ends."]));
        Ok(())
    }

    #[test]
    fn a_fence_in_the_lines_of_a_tag_is_code() -> TestResult {
        let text = "--- Does it.\n---@param x number A number:\n--- ```lua\n--- f(1)\n--- ```\n--- Then it ends.\n";
        assert_eq!(
            prose_of(text, &Tags::default(), DocStyle::default())?,
            owned(&["Does it.", "A number:", "Then it ends."])
        );
        Ok(())
    }

    #[test]
    fn luacats_reads_markdown_so_an_indent_of_three_spaces_is_no_code() -> TestResult {
        let text = "--- Does it:\n---@param x number\n---\n---   Still text here.\n";
        let classified = read(text, &Tags::default(), DocStyle::default())?;
        assert!(
            !classified.not_prose.values().any(|reason| *reason == NotProseReason::Code),
            "{:?}",
            classified.not_prose
        );
        Ok(())
    }

    #[test]
    fn the_tags_of_the_project_stay_on_top_of_the_format() -> TestResult {
        let text = doc("@contract x > 0\n@guide The guide.\n@param url string The URL.");
        let style = DocStyle::default();
        let project = tags(&["contract"], &["guide"]);
        assert_eq!(prose_of(&text, &project, style)?, owned(&["Does a thing.", "The guide.", "The URL."]));
        let project = tags(&["param"], &[]);
        assert_eq!(prose_of(&doc("@param url string The URL."), &project, style)?, owned(&["Does a thing."]));
        Ok(())
    }

    #[test]
    fn a_format_takes_a_block_by_its_marker_and_its_own_rule() {
        let style = DocStyle::default();
        let lines_of = |items: &[&str]| -> Vec<String> { items.iter().map(ToString::to_string).collect() };
        let ruby = (lines_of(&["# Does it.", "def f; end"]), vec![1]);
        let lua = (lines_of(&["--- Does it.", "---@param x number", "function f() end"]), vec![1, 2]);
        let read_cases = [
            (Language::Ruby, "#", &ruby),
            (Language::Ruby, "##", &ruby),
            (Language::Lua, "---", &lua),
            (Language::Lua, "----", &lua),
        ];
        for (language, marker, (lines, block)) in read_cases {
            assert!(reader_for(Some(language), marker, style, lines, block).is_some(), "{language:?} {marker}");
        }
        let comment_cases = [
            (Language::Ruby, "//", &ruby),
            (Language::Ruby, "###", &ruby),
            (Language::Lua, "--", &lua),
            (Language::Lua, "--[[", &lua),
            (Language::Rust, "---", &lua),
        ];
        for (language, marker, (lines, block)) in comment_cases {
            assert!(reader_for(Some(language), marker, style, lines, block).is_none(), "{language:?} {marker}");
        }
        let plain = lines_of(&["# Does it.", "x = 1"]);
        assert!(reader_for(Some(Language::Ruby), "#", style, &plain, &[1]).is_none());
        let inline = lines_of(&["local x = 1 --- A count."]);
        assert!(reader_for(Some(Language::Lua), "---", style, &inline, &[1]).is_none());
        let bare = lines_of(&["--- Does it.", "function f() end"]);
        assert!(reader_for(Some(Language::Lua), "---", style, &bare, &[1]).is_none());
        let ldoc = DocStyle { lua_doc: LuaDocStyle::LDoc, ..style };
        assert!(reader_for(Some(Language::Lua), "---", ldoc, &bare, &[1]).is_some());
        assert!(reader_for(Some(Language::Lua), "---", ldoc, &inline, &[1]).is_none());
    }

    #[test]
    fn the_code_of_a_doc_comment_is_not_a_line_that_the_marks_of_a_comment_decide() -> TestResult {
        let ruby = "# Does it.\n#\n# @param url [String] The URL.\n#     More of the URL.\ndef f; end\n";
        let classified = read_file("a.rb", ruby, &Tags::default(), DocStyle::default())?;
        let prose: Vec<String> = classified.segments.iter().map(|s| s.text().trim().to_string()).collect();
        assert_eq!(prose, owned(&["Does it.", "The URL.\nMore of the URL."]));
        // `markdown:string` in `script/provider/markdown.lua` puts a blank line after the `@*param*` line of
        // `getFunctionCommentMarkdown`, so five spaces after the dashes start a code block.
        let lua = "--- Does it.\n---@param url string The URL.\n---     More of the URL.\nfunction f() end\n";
        assert_eq!(prose_of(lua, &Tags::default(), DocStyle::default())?, owned(&["Does it.", "The URL."]));
        let lua = "--- Does it.\n---@param url string The URL.\n---  More of the URL.\nfunction f() end\n";
        assert_eq!(
            prose_of(lua, &Tags::default(), DocStyle::default())?,
            owned(&["Does it.", "The URL.\nMore of the URL."])
        );
        Ok(())
    }

    #[test]
    fn a_block_with_tags_of_both_styles_is_read_by_the_style_of_the_project() -> TestResult {
        let text =
            "--- Does a thing.\n-- @tparam string url The URL.\n---@param name string The name.\nfunction f() end\n";
        let luacats = DocStyle { lua_doc: LuaDocStyle::LuaCats, ..DocStyle::default() };
        assert_eq!(
            prose_of(text, &Tags::default(), luacats)?,
            owned(&["Does a thing.\n@tparam string url The URL.", "The name."])
        );
        assert_eq!(
            prose_of(text, &Tags::default(), ldoc_style())?,
            owned(&["Does a thing.", "The URL.", "string The name."])
        );
        Ok(())
    }

    #[test]
    fn a_block_that_the_style_does_not_read_is_a_comment() -> TestResult {
        let luacats = DocStyle { lua_doc: LuaDocStyle::LuaCats, ..DocStyle::default() };
        let text = "--- Does a thing.\n-- @tparam string url The URL.\nfunction f() end\n";
        assert_eq!(prose_of(text, &Tags::default(), luacats)?, owned(&["Does a thing.\n@tparam string url The URL."]));
        let text = "local x = 1 ---@type integer The count.\n";
        assert_eq!(prose_of(text, &Tags::default(), luacats)?, owned(&["The count."]));
        assert_eq!(prose_of(text, &Tags::default(), ldoc_style())?, owned(&["@type integer The count."]));
        Ok(())
    }

    type Roles = Vec<(usize, Option<NotProseReason>)>;

    fn roles_of(text: &str) -> Result<Roles, Box<dyn std::error::Error>> {
        let classified = read(text, &Tags::default(), DocStyle::default())?;
        let count = text.lines().count();
        Ok((1..=count).map(|number| (number, classified.not_prose.get(&number).copied())).collect())
    }

    const MARKUP: Option<NotProseReason> = Some(NotProseReason::Markup);
    const CODE: Option<NotProseReason> = Some(NotProseReason::Code);

    #[test]
    fn the_head_is_what_the_parser_of_luals_consumes() -> TestResult {
        // `convertTokens` reads the name as a `name` token, which holds `.`, `*` and `-`.
        // So `param.x` has no `docSwitch` case.
        let lines = vec!["-@param.x number The x.".to_string()];
        let parsed = parse::annotation(&lines, &[1], 0).ok_or("an annotation")?;
        assert!(!parsed.ok);
        // `docSwitch` case `param` returns nil without a name.
        // `buildLuaDoc` then makes a plain comment of the line.
        let lines = vec!["-@param".to_string()];
        assert!(!parse::annotation(&lines, &[1], 0).ok_or("an annotation")?.ok);
        let lines = vec!["-@field x".to_string()];
        assert!(!parse::annotation(&lines, &[1], 0).ok_or("an annotation")?.ok);
        // `headPos` is `^%-%s*@`.
        // A text that does not start with one dash and `@` is no annotation.
        assert!(parse::annotation(&["--@param x number".to_string()], &[1], 0).is_none());
        Ok(())
    }

    #[test]
    fn the_tail_comment_loses_the_mark_that_trim_tail_comment_removes() -> TestResult {
        // `trimTailComment` in `script/parser/luadoc.lua` removes one `@`, `#` or `--`, and the quotes of a string.
        let cases = [
            ("@param x number @The x.", "The x."),
            ("@param x number # The x.", "The x."),
            ("@param x number -- The x.", "The x."),
            ("@param x number \"The x.\"", "\"The x.\""),
            ("@param x number 'The x.'", "'The x.'"),
            ("@return string @The text.", "The text."),
            ("@field x string The x.", "The x."),
            ("@type string The x.", "The x."),
            ("@class Foo<T> The class.", "The class."),
            ("@meta mymod The file.", "The file."),
            ("@enum (key) Kind The kinds.", "The kinds."),
            ("@deprecated Use g.", "Use g."),
            ("@alias Mode 'r'|'w' The mode.", "The mode."),
            ("@generic T : table The type.", "The type."),
            ("@overload fun(a: integer): string The overload.", "The overload."),
            ("@param f async fun(a: integer): string The callback.", "The callback."),
            ("@param t [string, integer] The pair.", "The pair."),
            ("@param t table<string, fun(x: integer): boolean> The table.", "The table."),
            ("@param key `T` The key.", "The key."),
            ("@operator add(number): Vec The sum.", "The sum."),
            ("@cast x +string, -nil The cast.", "The cast."),
            ("@diagnostic disable-next-line: unused The reason.", "The reason."),
        ];
        for (head, want) in cases {
            let line = format!("-{head}");
            let parsed = parse::annotation(std::slice::from_ref(&line), &[1], 0).ok_or("an annotation")?;
            assert!(parsed.ok, "{head}");
            let end = parsed.ends[0].ok_or("an end")?;
            let start = parse::tail_start(&line, end);
            assert_eq!(&line[start..], want, "{head}");
        }
        Ok(())
    }

    #[test]
    fn a_tag_with_a_reference_or_a_version_is_markup_to_its_end() -> TestResult {
        // This is the rule of Tersely (ADR 22): `LuaLS` shows the text after `@see` as a comment.
        let text = doc("@see foo The foo.\n@version >5.1 For Lua.");
        assert_eq!(roles_of(&text)?, [(1, None), (2, MARKUP), (3, MARKUP), (4, None)]);
        Ok(())
    }

    #[test]
    fn a_type_in_brackets_takes_the_next_comment_lines() -> TestResult {
        // `slideToNextLine` takes the next line when the tokens end, and stops at a line that starts an annotation.
        let text = doc("@param opts {\n  id: number,\n  names: string[],\n} The options.\n@return string");
        assert_eq!(
            roles_of(&text)?,
            [(1, None), (2, MARKUP), (3, MARKUP), (4, MARKUP), (5, MARKUP), (6, MARKUP), (7, None)]
        );
        // `buildLuaDoc` keeps no tail comment after a type of many lines, so the text after it is markup.
        assert_eq!(prose_of(&text, &Tags::default(), DocStyle::default())?, owned(&["Does a thing."]));
        // `fun(` takes its arguments from the next line too.
        let text = doc("@param cb fun(\n  a: integer,\n  b: string,\n): boolean The callback.");
        assert_eq!(prose_of(&text, &Tags::default(), DocStyle::default())?, owned(&["Does a thing."]));
        // An annotation line stops the slide, so the table stays open and the parser reads the annotation.
        let text = doc("@param opts {\n@return string # The text.");
        assert_eq!(prose_of(&text, &Tags::default(), DocStyle::default())?, owned(&["Does a thing.", "The text."]));
        Ok(())
    }

    #[test]
    fn a_value_line_follows_any_type_after_plain_lines() -> TestResult {
        // `pushResume` in `parseType` takes the `---|` lines after the type of every annotation.
        // It skips the plain lines between them.
        let text = doc("@param mode string\n| 'r' # Read.\nA word.\n| 'w' # Write.");
        assert_eq!(
            prose_of(&text, &Tags::default(), DocStyle::default())?,
            owned(&["Does a thing.", "Read.\nA word.", "Write."])
        );
        // A line of pipes after a plain line that no type precedes is no value.
        let text = doc("A word.\n| 'w' # Write.");
        assert_eq!(
            prose_of(&text, &Tags::default(), DocStyle::default())?,
            owned(&["Does a thing.\nA word.\n| 'w' # Write."])
        );
        Ok(())
    }

    #[test]
    fn the_comment_of_a_value_starts_after_the_one_char_that_follows_the_value() {
        // `nextComm.text:match('%s*#?%s*(.+)', resume.finish - nextComm.start)` starts one char after the value.
        let line = "-| 'r' # Read.".to_string();
        let end = 6;
        assert_eq!(&line[parse::value_tail_start(&line, end)..], "Read.");
        let line = "-| 'r'# Read.".to_string();
        assert_eq!(&line[parse::value_tail_start(&line, end)..], "Read.");
        let line = "-| 'r' Read.".to_string();
        assert_eq!(&line[parse::value_tail_start(&line, end)..], "Read.");
    }

    #[test]
    fn four_spaces_after_the_dashes_are_code_because_luals_cuts_one_dash_only() -> TestResult {
        // `normalizeComment` in `script/core/hover/description.lua` removes the third dash and no space.
        let text = "--- Does it.\n---\n---    code\n---@param x number\n";
        assert_eq!(roles_of(text)?, [(1, None), (2, None), (3, CODE), (4, MARKUP)]);
        Ok(())
    }

    #[test]
    fn a_line_after_a_tag_with_a_tail_comment_starts_a_new_block_of_the_description() -> TestResult {
        // `markdown:string` puts a blank line after a line that starts with `@`.
        let text = "--- Does it.\n---@param x number The x.\n---    code\nfunction f(x) end\n";
        assert_eq!(roles_of(text)?, [(1, None), (2, None), (3, CODE), (4, None)]);
        // With no tail comment the line is no `@*param*` entry, so the paragraph continues.
        let text = "--- Does it.\n---@param x number\n---    code\nfunction f(x) end\n";
        assert_eq!(roles_of(text)?, [(1, None), (2, MARKUP), (3, None), (4, None)]);
        Ok(())
    }

    #[test]
    fn a_tail_comment_that_buildluadoc_drops_is_markup() -> TestResult {
        // `buildLuaDoc` reads `result.firstFinish or result.finish`.
        // An alias has no `firstFinish`, so its finish is on the last `---|` line.
        // A param has one, so it keeps its tail comment in the first line.
        let text = doc("@alias Mode 'r'|'w' The mode.\n| 'x'");
        assert_eq!(roles_of(&text)?, [(1, None), (2, MARKUP), (3, MARKUP), (4, None)]);
        let text = doc("@param mode 'r'|'w' The mode.\n| 'x'");
        assert_eq!(prose_of(&text, &Tags::default(), DocStyle::default())?, owned(&["Does a thing.", "The mode."]));
        Ok(())
    }

    #[test]
    fn an_unknown_annotation_with_a_space_is_a_description() -> TestResult {
        // `normalizeComment` returns nil for a text that starts with `@`, and `--- @foo` starts with a space.
        let text = "---@foo bar\n--- @foo bar\n---@param x number\nlocal x = 1\n";
        assert_eq!(roles_of(text)?, [(1, MARKUP), (2, None), (3, MARKUP), (4, None)]);
        Ok(())
    }

    #[test]
    fn the_quotes_of_a_tail_comment_that_is_one_string_are_no_prose() -> TestResult {
        let text = doc("@param x number \"The x.\"\n@param y number \"A \" and \"B\".");
        assert_eq!(
            prose_of(&text, &Tags::default(), DocStyle::default())?,
            owned(&["Does a thing.", "The x.", "\"A \" and \"B\"."])
        );
        Ok(())
    }
}
