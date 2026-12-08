// SPDX-License-Identifier: MIT
//! Reader for LDoc comments in Lua.

use std::sync::OnceLock;

use regex::Regex;

use crate::comments::doc_formats::{
    DocFormat, DocStyle, LuaDocStyle, Role, Row, byte_to_char_idx, mark_continuation, mark_head,
};
use crate::comments::extract::Language;
use crate::text::{Tags, match_tag};

fn is_named(name: &str) -> bool {
    matches!(name, "param" | "field" | "string" | "number" | "int" | "bool" | "func" | "tab" | "thread")
}

fn is_typed_named(name: &str) -> bool {
    matches!(name, "tparam" | "tfield")
}

fn is_typed(name: &str) -> bool {
    name == "treturn"
}

fn is_text(name: &str) -> bool {
    matches!(name, "return" | "raise" | "description" | "summary" | "fixme" | "todo" | "warning")
}

fn name_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"\A\s*[\w.:]+"))
}

fn word_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"\A\s*\S+"))
}

fn reference_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"@\{([^{}|\s]+)(?:\|([^{}]*))?\}"))
}

fn head_offset(name: &str, text: &str) -> Option<usize> {
    if is_text(name) {
        let trimmed = text.trim_start_matches([' ', '\t']);
        return Some(text.len() - trimmed.len());
    }
    let mut offset = 0usize;
    if is_typed_named(name) || is_typed(name) {
        let Some(found) = word_re().find(text) else {
            return Some(0);
        };
        offset = found.end();
    }
    if is_named(name) || is_typed_named(name) {
        let Some(found) = name_re().find(&text[offset..]) else {
            return Some(offset);
        };
        offset += found.end();
    } else if !is_typed(name) {
        return None;
    }
    let rest = &text[offset..];
    let trimmed = rest.trim_start_matches([' ', '\t']);
    Some(offset + (rest.len() - trimmed.len()))
}

fn tag_match(row: &Row) -> Option<(String, usize)> {
    if row.role.is_some() {
        return None;
    }
    let (sigil, name, end) = match_tag(&row.text)?;
    (sigil == '@').then_some((name, end))
}

/// Classifies each row of an LDoc comment as prose, markup, or code.
pub(crate) fn read_ldoc(rows: &mut [Row], tags: &Tags) {
    let mut index = 0usize;
    while index < rows.len() {
        let Some((name, tag_end)) = tag_match(&rows[index]) else {
            index += 1;
            continue;
        };
        let mut end = index + 1;
        while end < rows.len() && tag_match(&rows[end]).is_none() {
            end += 1;
        }
        if tags.line.contains(&name) || tags.paragraph.contains(&name) {
            index = end;
            continue;
        }
        if name == "usage" {
            let role = if rows[index].text[tag_end..].trim().is_empty() { Role::Markup } else { Role::Code };
            rows[index].decide(role, 0, false, true);
            for later in &mut rows[index + 1..end] {
                later.decide(Role::Code, 0, false, false);
            }
        } else {
            let mut texts_owned = Vec::with_capacity(end - index);
            texts_owned.push(rows[index].text[tag_end..].to_string());
            for later in &rows[index + 1..end] {
                texts_owned.push(later.text.clone());
            }
            let joined = texts_owned.join("\n");
            if let Some(offset) = head_offset(&name, &joined) {
                let text_refs: Vec<&str> = texts_owned.iter().map(String::as_str).collect();
                mark_head(rows, index, &text_refs, offset, tag_end);
                mark_continuation(&mut rows[index + 1..end], None);
            } else {
                rows[index].decide(Role::Markup, 0, false, true);
            }
        }
        index = end;
    }
}

/// Rewrites LDoc `@{name}` and `@{name|text}` cross references into Markdown spans or plain text.
pub(crate) fn clean(text: &str, columns: &[Option<usize>]) -> (String, Vec<Option<usize>>) {
    let mut chars: Vec<char> = text.chars().collect();
    let mut keep = vec![true; chars.len()];
    for caps in reference_re().captures_iter(text) {
        let Some(m) = caps.get(0) else {
            continue;
        };
        let c_start = byte_to_char_idx(text, m.start());
        let c_end = byte_to_char_idx(text, m.end());
        if let Some(label) = caps.get(2) {
            let c_label = byte_to_char_idx(text, label.start());
            for slot in &mut keep[c_start..c_label] {
                *slot = false;
            }
            keep[c_end - 1] = false;
        } else {
            keep[c_start] = false;
            chars[c_start + 1] = '`';
            chars[c_end - 1] = '`';
        }
    }
    let out_text: String =
        chars.into_iter().zip(keep.iter().copied()).filter_map(|(ch, kept)| kept.then_some(ch)).collect();
    let out_cols: Vec<Option<usize>> =
        columns.iter().copied().zip(keep).filter_map(|(col, kept)| kept.then_some(col)).collect();
    (out_text, out_cols)
}

/// Reports whether a Lua comment block opening with `---` starts at the beginning of a line.
pub(crate) fn matches_block(lines: &[String], block: &[usize]) -> bool {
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

/// Format reader for Lua LDoc comments.
pub(crate) struct LDoc;

impl DocFormat for LDoc {
    fn languages(&self) -> &'static [Language] {
        &[Language::Lua]
    }

    fn markers(&self) -> &'static [&'static str] {
        &["---", "----"]
    }

    fn matches(&self, style: DocStyle, lines: Option<&[String]>, block: Option<&[usize]>) -> bool {
        style.lua_doc == LuaDocStyle::LDoc
            && lines.zip(block).is_some_and(|(src_lines, blk)| matches_block(src_lines, blk))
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

    fn clean(&self, text: &str, columns: &[Option<usize>]) -> (String, Vec<Option<usize>>) {
        clean(text, columns)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;
    use crate::comments::classify::{Classified, classify, mark_code, own_code_lines};
    use crate::comments::extract::{comments_of, language_of};

    fn row(number: usize, text: &str) -> Row {
        let cols = (0..text.chars().count()).map(Some).collect();
        Row::new(number, text.to_string(), cols, "--".to_string())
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
        let cols: Vec<Option<usize>> = (0..line.chars().count()).map(Some).collect();
        let (cleaned, out_cols) = clean(line, &cols);
        assert_eq!(cleaned, "See \u{03b1} `other.thing` or that \u{03b2} function.");
        assert_eq!(out_cols.len(), cleaned.chars().count());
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
