// SPDX-License-Identifier: MIT
//! Reader for LuaCATS annotations (EmmyLua and LuaLS) in Lua.

use std::sync::OnceLock;

use fancy_regex::Regex as FancyRegex;
use regex::Regex;

use crate::comments::doc_formats::commonmark::MarkdownCode;
use crate::comments::doc_formats::{DocFormat, DocStyle, LuaDocStyle, Role, Row, mark_head};
use crate::comments::extract::Language;
use crate::text::Tags;

fn is_known_annotation(name: &str) -> bool {
    matches!(
        name,
        "alias"
            | "as"
            | "async"
            | "cast"
            | "class"
            | "deprecated"
            | "diagnostic"
            | "enum"
            | "field"
            | "generic"
            | "meta"
            | "module"
            | "nodiscard"
            | "operator"
            | "overload"
            | "package"
            | "param"
            | "private"
            | "protected"
            | "public"
            | "return"
            | "see"
            | "source"
            | "type"
            | "vararg"
            | "version"
    )
}

fn is_markup_line(name: &str) -> bool {
    matches!(name, "as" | "cast" | "diagnostic" | "operator" | "see" | "source" | "version")
}

fn is_no_head(name: &str) -> bool {
    matches!(name, "async" | "deprecated" | "nodiscard" | "package" | "private" | "protected" | "public")
}

fn name_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        crate::compile_regex(
            r"\A[A-Za-z_\u{0080}-\u{d7ff}\u{e000}-\u{10ffff}][\w.*\-\u{0080}-\u{d7ff}\u{e000}-\u{10ffff}]*",
        )
    })
}

fn integer_re() -> &'static FancyRegex {
    static RE: OnceLock<FancyRegex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_fancy_regex(r"\A-?[0-9]+(?!\.)"))
}

fn attribute_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"\A\([\w\s,]*\)"))
}

fn visibility_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"\A(?:public|protected|private|package)\s+"))
}

fn annotation_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"\A\s*@([A-Za-z_]\w*)"))
}

fn value_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"\A\s*\|"))
}

fn annotation_line_re() -> &'static FancyRegex {
    static RE: OnceLock<FancyRegex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_fancy_regex(r"---(?!-)\s*@([A-Za-z_]\w*)"))
}

fn space(text: &str, mut offset: usize) -> usize {
    while let Some(&b) = text.as_bytes().get(offset) {
        if matches!(b, b' ' | b'\t' | b'\x0b' | b'\x0c') {
            offset += 1;
        } else {
            break;
        }
    }
    offset
}

fn quoted(text: &str, mut offset: usize) -> usize {
    let Some(quote) = text[offset..].chars().next() else {
        return text.len();
    };
    offset += quote.len_utf8();
    while let Some(ch) = text[offset..].chars().next() {
        if ch == quote || ch == '\n' {
            break;
        }
        offset += ch.len_utf8();
        if ch == '\\'
            && let Some(escaped) = text[offset..].chars().next()
        {
            offset += escaped.len_utf8();
        }
    }
    if text[offset..].starts_with(quote) { (offset + quote.len_utf8()).min(text.len()) } else { offset.min(text.len()) }
}

fn line_end(text: &str, offset: usize) -> usize {
    text[offset..].find('\n').map_or(text.len(), |rel| offset + rel)
}

fn balanced(text: &str, offset: usize) -> usize {
    let Some(open_char) = text[offset..].chars().next() else {
        return line_end(text, offset);
    };
    let close_char = match open_char {
        '(' => ')',
        '{' => '}',
        '[' => ']',
        _ => '>',
    };
    let mut depth: isize = 0;
    let mut index = offset;
    while let Some(ch) = text[index..].chars().next() {
        if matches!(ch, '"' | '\'' | '`') {
            index = quoted(text, index);
            continue;
        }
        if ch == open_char {
            depth += 1;
        } else if ch == close_char {
            depth -= 1;
        }
        index += ch.len_utf8();
        if depth == 0 {
            return index;
        }
    }
    line_end(text, offset)
}

fn suffixes(text: &str, mut offset: usize) -> usize {
    loop {
        if text[offset..].starts_with('<') {
            offset = balanced(text, offset);
        } else if text[offset..].starts_with("[]") {
            offset += 2;
        } else {
            return offset;
        }
    }
}

fn function(text: &str, mut offset: usize) -> Option<usize> {
    let mut found = name_re().find(&text[offset..]);
    if let Some(m) = found
        && m.as_str() == "async"
    {
        offset = space(text, offset + m.end());
        found = name_re().find(&text[offset..]);
    }
    let m = found?;
    if m.as_str() != "fun" {
        return None;
    }
    offset += m.end();
    if text[offset..].starts_with('<') {
        offset = balanced(text, offset);
    }
    if !text[offset..].starts_with('(') {
        return Some(offset);
    }
    offset = balanced(text, offset);
    let after = space(text, offset);
    if !text[after..].starts_with(':') {
        return Some(offset);
    }
    let after_colon = space(text, after + 1);
    let paren = text[after_colon..].starts_with('(');
    let mut after = space(text, after_colon + usize::from(paren));
    loop {
        if let Some(label) = name_re().find(&text[after..]) {
            let label_end = after + label.end();
            if text[label_end..].starts_with(':') {
                after = space(text, label_end + 1);
            }
        }
        let Some(end) = type_end(text, after) else {
            break;
        };
        offset = end;
        after = space(text, end);
        if !text[after..].starts_with(',') {
            break;
        }
        after = space(text, after + 1);
    }
    if paren && text[after..].starts_with(')') {
        offset = after + 1;
    }
    Some(offset)
}

fn unit(text: &str, offset: usize) -> Option<usize> {
    let ch = text[offset..].chars().next()?;
    if let Some(end) = function(text, offset) {
        return Some(suffixes(text, end));
    }
    if matches!(ch, '"' | '\'') {
        return Some(suffixes(text, quoted(text, offset)));
    }
    if ch == '`' {
        return Some(text[offset + 1..].find('`').map_or(text.len(), |rel| offset + 1 + rel + 1));
    }
    if matches!(ch, '(' | '{' | '[') {
        return Some(suffixes(text, balanced(text, offset)));
    }
    if let Some(found) = integer_re().find(&text[offset..]).ok().flatten() {
        return Some(offset + found.end());
    }
    if let Some(found) = name_re().find(&text[offset..]) {
        return Some(suffixes(text, offset + found.end()));
    }
    if text[offset..].starts_with("...") {
        return Some(offset + 3);
    }
    None
}

fn type_end(text: &str, mut offset: usize) -> Option<usize> {
    let mut end: Option<usize> = None;
    while let Some(found) = unit(text, offset) {
        end = Some(found);
        let after = space(text, found);
        if !text[after..].starts_with('|') {
            break;
        }
        offset = space(text, after + 1);
    }
    if let Some(e) = end
        && text[e..].starts_with('?')
    {
        return Some(e + 1);
    }
    end
}

fn name_end(text: &str, offset: usize) -> Option<usize> {
    if let Some(found) = name_re().find(&text[offset..]) {
        return Some(offset + found.end());
    }
    text[offset..].starts_with("...").then_some(offset + 3)
}

fn after_names(text: &str, mut offset: usize) -> usize {
    while let Some(end) = name_end(text, offset) {
        offset = end;
        let mut after = space(text, offset);
        if text[after..].starts_with(':') {
            offset = type_end(text, space(text, after + 1)).unwrap_or(offset);
            after = space(text, offset);
        }
        if !text[after..].starts_with(',') {
            break;
        }
        offset = space(text, after + 1);
    }
    offset
}

fn types_list(text: &str, mut offset: usize) -> usize {
    let mut end = offset;
    while let Some(found) = type_end(text, offset) {
        end = found;
        let after = space(text, found);
        if !text[after..].starts_with(',') {
            break;
        }
        offset = space(text, after + 1);
    }
    end
}

fn optional(text: &str, offset: usize) -> usize {
    offset + usize::from(text[offset..].starts_with('?'))
}

fn class_or_alias_head_end(tag: &str, text: &str, mut start: usize) -> usize {
    if let Some(found) = attribute_re().find(&text[start..]) {
        start = space(text, start + found.end());
    }
    let Some(mut end) = name_end(text, start) else {
        return start;
    };
    if text[end..].starts_with('<') {
        end = balanced(text, end);
    }
    if tag == "enum" {
        return end;
    }
    let mut after = space(text, end);
    if tag == "alias" {
        return type_end(text, after).unwrap_or(end);
    }
    if !text[after..].starts_with(':') {
        return end;
    }
    end = after + 1;
    loop {
        after = space(text, end);
        if text[after..].starts_with('{') || text[after..].starts_with('[') {
            end = balanced(text, after);
        } else if let Some(found) = name_re().find(&text[after..]) {
            end = suffixes(text, after + found.end());
        } else {
            return end;
        }
        after = space(text, end);
        if !text[after..].starts_with(',') {
            return end;
        }
        end = after + 1;
    }
}

fn field_head_end(text: &str, mut start: usize) -> usize {
    if let Some(word) = visibility_re().find(&text[start..]) {
        let word_end = start + word.end();
        let only_name_on_line = name_re().find(&text[word_end..]).is_some_and(|name| {
            let after_name = space(text, word_end + name.end());
            text[after_name..].split('\n').next().unwrap_or("").trim().is_empty()
        });
        if !only_name_on_line {
            start = word_end;
        }
    }
    let end = if text[start..].starts_with('[') { Some(balanced(text, start)) } else { name_end(text, start) };
    let Some(mut end) = end else {
        return start;
    };
    end = optional(text, end);
    type_end(text, space(text, end)).unwrap_or(end)
}

fn return_head_end(text: &str, start: usize) -> usize {
    let mut end = start;
    while let Some(found) = type_end(text, end) {
        end = optional(text, found);
        let mut after = space(text, end);
        if let Some(label) = name_end(text, after) {
            end = label;
        }
        after = space(text, end);
        if !text[after..].starts_with(',') {
            break;
        }
        end = space(text, after + 1);
    }
    end
}

fn head_end(tag: &str, text: &str) -> Option<usize> {
    let start = space(text, 0);
    if is_no_head(tag) {
        return Some(start);
    }
    if is_markup_line(tag) {
        return Some(line_end(text, start));
    }
    match tag {
        "alias" | "class" | "enum" => Some(class_or_alias_head_end(tag, text, start)),
        "param" => {
            let Some(mut end) = name_end(text, start) else {
                return Some(start);
            };
            end = optional(text, end);
            Some(type_end(text, space(text, end)).unwrap_or(end))
        }
        "field" => Some(field_head_end(text, start)),
        "return" => Some(return_head_end(text, start)),
        "type" | "vararg" => Some(types_list(text, start)),
        "generic" => Some(after_names(text, start)),
        "overload" => Some(function(text, start).unwrap_or(start)),
        "meta" => Some(name_end(text, start).unwrap_or(start)),
        "module" => {
            if text[start..].starts_with('"') || text[start..].starts_with('\'') {
                Some(quoted(text, start))
            } else {
                Some(start)
            }
        }
        _ => None,
    }
}

fn description_start(text: &str, offset: usize) -> usize {
    let start = space(text, offset);
    for mark in ["#", "--"] {
        if text[start..].starts_with(mark) {
            return space(text, start + mark.len());
        }
    }
    start
}

fn match_annotation(row: &Row) -> Option<(String, usize)> {
    if row.marker != "---" {
        return None;
    }
    let caps = annotation_re().captures(&row.text)?;
    let name = caps.get(1)?.as_str().to_string();
    let end = caps.get(0)?.end();
    Some((name, end))
}

/// Classifies each row of a LuaCATS comment block as prose, markup, or code.
pub(crate) fn read_luacats(rows: &mut [Row], tags: &Tags) {
    let mut code = MarkdownCode::plain();
    let mut after_type = false;
    for index in 0..rows.len() {
        if rows[index].role.is_some() || rows[index].blank() {
            code.settle(&rows[index]);
            if rows[index].role.is_none() && code.reads(&rows[index], true) {
                rows[index].role = Some(Role::Code);
            }
            continue;
        }
        if let Some((name, ann_end)) = match_annotation(&rows[index]) {
            let project_tag = tags.line.contains(&name) || tags.paragraph.contains(&name);
            if !is_known_annotation(&name) {
                if !project_tag {
                    rows[index].decide(Role::Markup, 0, false, true);
                    continue;
                }
            } else if !project_tag {
                let mut texts_owned = vec![rows[index].text[ann_end..].to_string()];
                for later in &rows[index + 1..] {
                    if later.marker != "---" || later.blank() || later.text.trim_start().starts_with(['@', '|']) {
                        break;
                    }
                    texts_owned.push(later.text.clone());
                }
                let joined = texts_owned.join("\n");
                if let Some(offset) = head_end(&name, &joined) {
                    let start = description_start(&joined, offset);
                    let text_refs: Vec<&str> = texts_owned.iter().map(String::as_str).collect();
                    mark_head(rows, index, &text_refs, start, ann_end);
                }
                code.settle(&rows[index]);
                after_type = true;
                continue;
            }
        }
        if after_type
            && rows[index].marker == "---"
            && let Some(value) = value_re().find(&rows[index].text)
        {
            let after_val = space(&rows[index].text, value.end());
            let end = unit(&rows[index].text, after_val);
            let start = description_start(&rows[index].text, end.unwrap_or(rows[index].text.len()));
            if rows[index].text[start..].trim().is_empty() {
                rows[index].decide(Role::Markup, 0, false, true);
            } else {
                rows[index].decide(Role::Prose, start, true, true);
            }
            continue;
        }
        after_type = false;
        if code.reads(&rows[index], true) {
            rows[index].role = Some(Role::Code);
        }
    }
}

/// Reports whether a Lua comment block contains a recognized `---@annotation`.
pub(crate) fn matches_block(lines: &[String], block: &[usize]) -> bool {
    block.iter().any(|&number| {
        number
            .checked_sub(1)
            .and_then(|idx| lines.get(idx))
            .and_then(|line| annotation_line_re().captures(line).ok().flatten())
            .and_then(|caps| caps.get(1))
            .is_some_and(|m| is_known_annotation(m.as_str()))
    })
}

/// Format reader for LuaCATS annotations.
pub(crate) struct LuaCats;

impl DocFormat for LuaCats {
    fn languages(&self) -> &'static [Language] {
        &[Language::Lua]
    }

    fn markers(&self) -> &'static [&'static str] {
        &["---", "----"]
    }

    fn matches(&self, style: DocStyle, lines: Option<&[String]>, block: Option<&[usize]>) -> bool {
        style.lua_doc == LuaDocStyle::LuaCats
            && lines.zip(block).is_some_and(|(src_lines, blk)| matches_block(src_lines, blk))
    }

    fn dedent(&self) -> bool {
        true
    }

    fn joins(&self, first: &str, marker: &str, style: DocStyle) -> bool {
        style.lua_doc == LuaDocStyle::LuaCats && super::ldoc::joins(first, marker)
    }

    fn read(&self, rows: &mut [Row], tags: &Tags, _style: DocStyle) {
        read_luacats(rows, tags);
    }

    fn clean(&self, text: &str, columns: &[Option<usize>]) -> (String, Vec<Option<usize>>) {
        super::ldoc::clean(text, columns)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, HashSet};

    use super::*;
    use crate::comments::classify::{Classified, NotProseReason, classify, mark_code, own_code_lines};
    use crate::comments::doc_formats::reader_for;
    use crate::comments::extract::{comments_of, language_of};

    fn row(number: usize, text: &str, marker: &str) -> Row {
        let cols = (0..text.chars().count()).map(Some).collect();
        Row::new(number, text.to_string(), cols, marker.to_string())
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
        assert_eq!(rows[3].role, Some(Role::Prose));
        assert_eq!(&rows[3].text[rows[3].start..], "The options.");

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
        Ok(classify(&lines, &comments, &HashSet::new(), tags, language, style))
    }

    fn prose_of(text: &str, tags: &Tags, style: DocStyle) -> Result<Vec<String>, Box<dyn std::error::Error>> {
        Ok(read(text, tags, style)?.segments.iter().map(|segment| segment.text().trim().to_string()).collect())
    }

    fn tags(line: &[&str], paragraph: &[&str]) -> Tags {
        Tags {
            line: line.iter().map(ToString::to_string).collect(),
            paragraph: paragraph.iter().map(ToString::to_string).collect(),
        }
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
            ("@see https://example.com/page#part", None),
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
            assert!(
                reader_for(Some(language), marker, style, Some(lines), Some(block)).is_some(),
                "{language:?} {marker}"
            );
        }
        let comment_cases = [
            (Language::Ruby, "//", &ruby),
            (Language::Ruby, "###", &ruby),
            (Language::Lua, "--", &lua),
            (Language::Lua, "--[[", &lua),
            (Language::Rust, "---", &lua),
        ];
        for (language, marker, (lines, block)) in comment_cases {
            assert!(
                reader_for(Some(language), marker, style, Some(lines), Some(block)).is_none(),
                "{language:?} {marker}"
            );
        }
        let plain = lines_of(&["# Does it.", "x = 1"]);
        assert!(reader_for(Some(Language::Ruby), "#", style, Some(&plain), Some(&[1])).is_none());
        let inline = lines_of(&["local x = 1 --- A count."]);
        assert!(reader_for(Some(Language::Lua), "---", style, Some(&inline), Some(&[1])).is_none());
        let bare = lines_of(&["--- Does it.", "function f() end"]);
        assert!(reader_for(Some(Language::Lua), "---", style, Some(&bare), Some(&[1])).is_none());
        let ldoc = DocStyle { lua_doc: LuaDocStyle::LDoc, ..style };
        assert!(reader_for(Some(Language::Lua), "---", ldoc, Some(&bare), Some(&[1])).is_some());
        assert!(reader_for(Some(Language::Lua), "---", ldoc, Some(&inline), Some(&[1])).is_none());
    }

    #[test]
    fn the_code_of_a_doc_comment_is_not_a_line_that_the_marks_of_a_comment_decide() -> TestResult {
        let ruby = "# Does it.\n#\n# @param url [String] The URL.\n#     More of the URL.\ndef f; end\n";
        let classified = read_file("a.rb", ruby, &Tags::default(), DocStyle::default())?;
        let prose: Vec<String> = classified.segments.iter().map(|s| s.text().trim().to_string()).collect();
        assert_eq!(prose, owned(&["Does it.", "The URL.\nMore of the URL."]));
        let lua = "--- Does it.\n---@param url string The URL.\n---     More of the URL.\nfunction f() end\n";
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
}
