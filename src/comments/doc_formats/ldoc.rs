// SPDX-License-Identifier: MIT
//! This module reads LDoc comments in Lua.

use std::sync::LazyLock;

use regex::Regex;

use crate::comments::doc_formats::inline::Edit;
use crate::comments::doc_formats::{DocFormat, DocStyle, Edited, LuaDocStyle, Row, mark_continuation, mark_head};
use crate::comments::extract::Language;
use crate::text::{DocTag, Tags, match_tag};

/// The kind of an LDoc tag name sets where its head ends.
#[derive(Clone, Copy)]
enum Shape {
    /// This variant represents a tag whose text follows at once, such as `return` and `todo`.
    Text,
    /// This variant represents a tag whose name follows, as for `param`, `field` and the like.
    Named,
    /// A type and a name follow: `tparam` and `tfield`.
    TypedNamed,
    /// This variant represents a tag whose type follows, as for `treturn`.
    Typed,
}

impl Shape {
    fn of(name: &str) -> Option<Self> {
        match name {
            "return" | "raise" | "description" | "summary" | "fixme" | "todo" | "warning" => Some(Self::Text),
            "param" | "field" | "string" | "number" | "int" | "bool" | "func" | "tab" | "thread" => Some(Self::Named),
            "tparam" | "tfield" => Some(Self::TypedNamed),
            "treturn" => Some(Self::Typed),
            _ => None,
        }
    }
}

static NAME_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"\A\s*[\w.:]+"));

static WORD_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"\A\s*\S+"));

static REFERENCE_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"@\{([^{}|\s]+)(?:\|([^{}]*))?\}"));

fn head_offset(shape: Shape, text: &str) -> usize {
    if matches!(shape, Shape::Text) {
        return text.len() - text.trim_start_matches([' ', '\t']).len();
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
    let rest = &text[offset..];
    offset + rest.len() - rest.trim_start_matches([' ', '\t']).len()
}

/// This enum holds what an LDoc tag row asks of the reader.
#[derive(Clone, Copy)]
enum Tag {
    /// This variant represents a tag of the project, which the reader leaves alone.
    Project,
    Usage,
    /// This variant represents a tag with the head of this shape.
    /// The shape is `None` for a tag that LDoc does not know.
    Head(Option<Shape>),
}

/// Returns the tag that opens `row` and the byte index where its name ends.
fn tag_match(row: &Row, tags: &Tags) -> Option<(Tag, usize)> {
    if row.role.is_some() {
        return None;
    }
    let DocTag { sigil, name, end } = match_tag(&row.text)?;
    if sigil != '@' {
        return None;
    }
    let tag = if tags.contains(name) {
        Tag::Project
    } else if name == "usage" {
        Tag::Usage
    } else {
        Tag::Head(Shape::of(name))
    };
    Some((tag, end))
}

/// Classifies each row of an LDoc comment as prose, markup, or code.
fn read_ldoc(rows: &mut [Row], tags: &Tags) {
    let starts: Vec<(usize, Tag, usize)> = rows
        .iter()
        .enumerate()
        .filter_map(|(index, row)| tag_match(row, tags).map(|(tag, tag_end)| (index, tag, tag_end)))
        .collect();
    for (position, &(index, tag, tag_end)) in starts.iter().enumerate() {
        let end = starts.get(position + 1).map_or(rows.len(), |next| next.0);
        match tag {
            Tag::Project => {}
            Tag::Usage => {
                if rows[index].text[tag_end..].trim().is_empty() {
                    rows[index].tag_markup();
                } else {
                    rows[index].tag_code();
                }
                for later in &mut rows[index + 1..end] {
                    later.code();
                }
            }
            Tag::Head(shape) => {
                if mark_head(rows, index, end, tag_end, |text| shape.map(|shape| head_offset(shape, text))) {
                    mark_continuation(&mut rows[index + 1..end], None);
                } else {
                    rows[index].tag_markup();
                }
            }
        }
    }
}

/// Rewrites LDoc `@{name}` and `@{name|text}` cross references into Markdown spans or plain text.
pub(crate) fn clean_ldoc(text: &str, columns: &[Option<u32>]) -> Option<Edited> {
    let mut edit = Edit::new(text, columns);
    for caps in REFERENCE_RE.captures_iter(text) {
        let Some(m) = caps.get(0) else {
            continue;
        };
        edit.keep(m.start());
        if let Some(label) = caps.get(2) {
            edit.drop(label.start());
            edit.keep(label.end());
            edit.drop(m.end());
        } else {
            edit.drop(m.start() + 1);
            edit.swap(m.start() + 1, "`");
            edit.swap(m.end() - 1, "`");
        }
    }
    edit.done()
}

/// Reports whether a Lua comment block opening with `---` starts at the beginning of a line.
fn matches_block(lines: &[String], block: &[usize]) -> bool {
    block
        .first()
        .and_then(|&number| number.checked_sub(1))
        .and_then(|idx| lines.get(idx))
        .is_some_and(|line| line.trim_start().starts_with("--"))
}

/// Reports whether a `--` line continues a Lua doc comment block opened with `---`.
pub(crate) fn joins(first: &str, marker: &str) -> bool {
    marker == "--" && first.starts_with("---")
}

pub(crate) struct LDoc;

impl DocFormat for LDoc {
    fn languages(&self) -> &'static [Language] {
        &[Language::Lua]
    }

    fn markers(&self) -> &'static [&'static str] {
        &["---", "----"]
    }

    fn matches(&self, style: DocStyle, lines: &[String], block: &[usize]) -> bool {
        style.lua_doc == LuaDocStyle::LDoc && matches_block(lines, block)
    }

    fn dedent(&self) -> bool {
        true
    }

    fn joins(&self, first: &str, marker: &str, style: DocStyle) -> bool {
        style.lua_doc == LuaDocStyle::LDoc && joins(first, marker)
    }

    fn read(&self, rows: &mut [Row], tags: &Tags, _style: DocStyle) {
        read_ldoc(rows, tags);
    }

    fn clean(&self, text: &str, columns: &[Option<u32>]) -> Option<Edited> {
        clean_ldoc(text, columns)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::comments::classify::{Classified, classify, mark_code, own_code_lines};
    use crate::comments::doc_formats::Role;
    use crate::comments::doc_formats::testing::applied;
    use crate::comments::extract::{comments_of, language_of};
    use crate::document::places_of;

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
        read_ldoc(&mut rows, &tags);

        assert_eq!(rows[0].role, None);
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
}
