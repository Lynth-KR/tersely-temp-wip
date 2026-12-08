// SPDX-License-Identifier: MIT
//! Reader for YARD doc comments in Ruby.

use std::sync::OnceLock;

use fancy_regex::Regex as FancyRegex;
use regex::Regex;

use crate::comments::doc_formats::commonmark::MarkdownCode;
use crate::comments::doc_formats::{
    DocFormat, DocStyle, Role, Row, byte_to_char_idx, char_to_byte_idx, mark_continuation, mark_head,
};
use crate::comments::extract::Language;
use crate::text::Tags;

const TYPES_OPEN: &str = "[({<";
const TYPES_CLOSE: &str = ">})]";

fn is_types_and_name(name: &str) -> bool {
    matches!(name, "param" | "attr" | "attr_reader" | "attr_writer" | "yieldparam")
}

fn is_types(name: &str) -> bool {
    matches!(name, "return" | "raise" | "yield" | "yieldreturn")
}

fn is_text(name: &str) -> bool {
    matches!(name, "abstract" | "deprecated" | "note" | "todo")
}

fn is_nested(name: &str) -> bool {
    matches!(name, "attribute" | "macro" | "method" | "overload")
}

fn is_line_directive(name: &str) -> bool {
    matches!(name, "endgroup" | "group" | "scope" | "visibility")
}

fn is_old_directive(name: &str) -> bool {
    matches!(name, "attribute" | "endgroup" | "group" | "macro" | "method" | "scope" | "visibility")
}

fn meta_re() -> &'static FancyRegex {
    static RE: OnceLock<FancyRegex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_fancy_regex(r"\A@(!)?((?:\w\.?)+)(?=\s|\z)"))
}

fn link_re() -> &'static FancyRegex {
    static RE: OnceLock<FancyRegex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_fancy_regex(r"\{(?!\})([^\s{}]+)(?:\s+([^{}]*?\S))?\}"))
}

fn code_plus_re() -> &'static FancyRegex {
    static RE: OnceLock<FancyRegex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_fancy_regex(r"(?<![\w+])\+(?=[^\s+])([^+\n]*?[^\s+]|[^\s+])\+(?![\w+])"))
}

fn span_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"`[^`]*`?"))
}

fn method_name_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        crate::compile_regex(r"\A(?:[a-zA-Z_]\w*[!?=]?|\[\]=?|\*\*|[-+~]@?|[/%&|^`]|<[<=]?>?|>[>=]?|===?|=~|![~=]?)")
    })
}

fn single_quoted_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"'.+?'"))
}

fn double_quoted_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r#"".+?""#))
}

fn definition_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        crate::compile_regex(
            r"\A\s*(?:(?:private|protected|public|module_function)\s+)?(?:(?:def|class|module|attr_reader|attr_writer|attr_accessor|attr|alias_method|alias)\b|[A-Z]\w*\s*(?:\|\|)?=[^=~])",
        )
    })
}

fn directive_line_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"\A\s*#+ ?@!(?:\w\.?)+(?:\s|\z)"))
}

fn scan_types(text: &str, opening: &str, closing: &str) -> Option<(bool, usize)> {
    let mut end = 0usize;
    let mut has_before = false;
    let mut has_item = false;
    let mut level: isize = 0;
    let mut seen_space = false;
    let mut last: Option<char> = None;
    let mut index = 0usize;
    let mut closed = false;

    while let Some(ch) = text[index..].chars().next() {
        if ch == '"' || ch == '\'' {
            let quoted = if ch == '"' {
                double_quoted_re().find(&text[index..])
            } else {
                single_quoted_re().find(&text[index..])
            };
            if let Some(m) = quoted {
                has_item = true;
                index += m.as_str().len();
                continue;
            }
        }
        if level > 0
            && ch == '#'
            && let Some(method) = method_name_re().find(&text[index + 1..])
        {
            has_item = true;
            index += method.end() + 1;
            continue;
        }
        if opening.contains(ch) {
            if level > 0 {
                has_item = true;
            }
            level += 1;
        } else if closing.contains(ch) {
            if !(last == Some('=') && ch == '>') {
                level -= 1;
            }
            if level == 0 {
                end = index + ch.len_utf8();
                closed = true;
                break;
            }
            has_item = true;
        } else if ch == ',' && level == 1 {
            has_item = true;
        } else if !ch.is_whitespace() && level == 0 {
            if seen_space && !has_item {
                end = index + ch.len_utf8();
                closed = true;
                break;
            }
            has_before = true;
        } else if (ch == ' ' || ch == '\t') && level == 0 && has_before {
            seen_space = true;
        } else if level >= 1 {
            has_item = true;
        } else if level == 0 && ch == '\n' {
            end = index + ch.len_utf8();
            closed = true;
            break;
        }
        last = Some(ch);
        index += ch.len_utf8();
    }

    if !closed || !has_item {
        return None;
    }
    Some((has_before, end))
}

fn skip_space(text: &str, offset: usize) -> usize {
    let rest = &text[offset..];
    let advance = rest.char_indices().find(|&(_, ch)| !ch.is_whitespace()).map_or(rest.len(), |(idx, _)| idx);
    offset + advance
}

fn skip_word(text: &str, offset: usize) -> usize {
    let rest = &text[offset..];
    let advance = rest.char_indices().find(|&(_, ch)| ch.is_whitespace()).map_or(rest.len(), |(idx, _)| idx);
    offset + advance
}

fn types_head(text: &str, named: bool) -> Option<usize> {
    let found = scan_types(text, TYPES_OPEN, TYPES_CLOSE);
    let mut offset = found.map_or(0, |(_, end)| end);
    if let Some((has_before, _)) = found
        && has_before
    {
        return if named { Some(skip_space(text, offset)) } else { None };
    }
    if named {
        offset = skip_word(text, skip_space(text, offset));
    }
    Some(skip_space(text, offset))
}

fn option_head(text: &str) -> usize {
    let offset = skip_word(text, skip_space(text, 0));
    let rest = &text[offset..];
    let found = scan_types(rest, "[{<", "]}>");
    let mut start = found.map_or(0, |(_, end)| end);
    if found.is_none_or(|(has_before, _)| !has_before) {
        start = skip_word(rest, skip_space(rest, start));
    }
    start = skip_space(rest, start);
    if rest[start..].starts_with('(')
        && let Some((_, end)) = scan_types(&rest[start..], "(", ")")
    {
        start = skip_space(rest, start + end);
    }
    offset + start
}

fn head_offset(name: &str, text: &str) -> Option<usize> {
    if is_types_and_name(name) {
        types_head(text, true)
    } else if is_types(name) {
        types_head(text, false)
    } else if name == "option" {
        Some(option_head(text))
    } else if name == "see" {
        Some(skip_space(text, skip_word(text, skip_space(text, 0))))
    } else if is_text(name) {
        Some(skip_space(text, 0))
    } else {
        None
    }
}

fn tag_extent(rows: &[Row], index: usize, base: usize) -> usize {
    let mut inside = 0usize;
    let mut end = index + 1;
    for (rel, row) in rows[index + 1..].iter().enumerate() {
        if row.blank() {
            continue;
        }
        let row_indent = row.indent();
        if row_indent <= base {
            break;
        }
        let indent = row_indent - base;
        if inside > 0 && indent < inside {
            break;
        }
        if inside == 0 {
            inside = indent;
        }
        end = index + 1 + rel + 1;
    }
    end
}

struct MetaMatch {
    has_bang: bool,
    name: String,
    end: usize,
}

fn match_meta(row: &Row, base: usize) -> Option<MetaMatch> {
    if row.blank() || row.indent() != base || row.role.is_some() {
        return None;
    }
    let byte_base = char_to_byte_idx(&row.text, base);
    let caps = meta_re().captures(&row.text[byte_base..]).ok()??;
    let m = caps.get(0)?;
    let name = caps.get(2)?.as_str().to_string();
    Some(MetaMatch { has_bang: caps.get(1).is_some(), name, end: byte_base + m.end() })
}

fn read_region(rows: &mut [Row], base: usize, tags: &Tags) {
    let mut code = MarkdownCode::new(None, false, 1, None);
    let mut index = 0usize;
    while index < rows.len() {
        let Some(found) = match_meta(&rows[index], base) else {
            if rows[index].role.is_some() {
                code.settle(&rows[index]);
            } else if code.reads(&rows[index], true) {
                rows[index].role = Some(Role::Code);
            }
            index += 1;
            continue;
        };
        let end = tag_extent(rows, index, base);
        read_tag(rows, index, end, &found, tags, &mut code);
        code.settle(&rows[end - 1]);
        index = end;
    }
}

fn read_tag(rows: &mut [Row], index: usize, end: usize, found: &MetaMatch, tags: &Tags, code: &mut MarkdownCode<'_>) {
    let name = found.name.as_str();
    let directive = found.has_bang || is_old_directive(name);
    if tags.line.contains(name) || tags.paragraph.contains(name) {
        return;
    }
    if directive && name == "parse" && found.has_bang {
        for later in &mut rows[index..end] {
            later.decide(Role::Code, 0, false, false);
        }
    } else if name == "example" && !directive {
        rows[index].decide(Role::Markup, 0, false, true);
        for later in &mut rows[index + 1..end] {
            later.decide(Role::Code, 0, false, false);
        }
    } else if is_nested(name) || is_line_directive(name) {
        if !(directive || name == "overload") {
            rows[index].decide(Role::Markup, 0, false, true);
            return;
        }
        rows[index].decide(Role::Markup, 0, false, true);
        if is_nested(name)
            && let Some(sub_base) = rows[index + 1..end].iter().filter(|later| !later.blank()).map(Row::indent).min()
        {
            read_region(&mut rows[index + 1..end], sub_base, tags);
        }
    } else if !directive {
        let first = rows[index].text[found.end..].trim_start_matches([' ', '\t']).to_string();
        let tag_end = rows[index].text.len() - first.len();
        let mut texts_owned = Vec::with_capacity(end - index);
        texts_owned.push(first);
        for later in &rows[index + 1..end] {
            texts_owned.push(later.text.clone());
        }
        let joined = texts_owned.join("\n");
        let offset = match head_offset(name, &joined) {
            Some(off) => off,
            None if is_types(name) || is_types_and_name(name) => 0,
            None => {
                rows[index].decide(Role::Markup, 0, false, true);
                return;
            }
        };
        let text_refs: Vec<&str> = texts_owned.iter().map(String::as_str).collect();
        mark_head(rows, index, &text_refs, offset, tag_end);
        mark_continuation(&mut rows[index + 1..end], Some(code));
    } else {
        rows[index].decide(Role::Markup, 0, false, true);
    }
}

/// Classifies each row of a YARD doc comment as prose, markup, or code.
pub(crate) fn read_yard(rows: &mut [Row], tags: &Tags) {
    read_region(rows, 0, tags);
}

/// Rewrites YARD `{Name}`, `{Name text}`, and `+code+` inline spans into Markdown spans.
pub(crate) fn clean(text: &str, columns: &[Option<usize>]) -> (String, Vec<Option<usize>>) {
    let spans: Vec<(usize, usize)> = span_re().find_iter(text).map(|m| (m.start(), m.end())).collect();
    let inside = |byte_start: usize| spans.iter().any(|&(a, b)| a <= byte_start && byte_start < b);

    let mut chars: Vec<char> = text.chars().collect();
    let mut keep = vec![true; chars.len()];
    for caps in link_re().captures_iter(text).flatten() {
        let Some(m) = caps.get(0) else {
            continue;
        };
        if inside(m.start()) {
            continue;
        }
        let c_start = byte_to_char_idx(text, m.start());
        let c_end = byte_to_char_idx(text, m.end());
        if let Some(label) = caps.get(2) {
            let c_label = byte_to_char_idx(text, label.start());
            for slot in &mut keep[c_start..c_label] {
                *slot = false;
            }
            keep[c_end - 1] = false;
        } else {
            chars[c_start] = '`';
            chars[c_end - 1] = '`';
        }
    }
    for m in code_plus_re().find_iter(text).flatten() {
        if !inside(m.start()) {
            let c_start = byte_to_char_idx(text, m.start());
            let c_end = byte_to_char_idx(text, m.end());
            chars[c_start] = '`';
            chars[c_end - 1] = '`';
        }
    }
    let out_text: String =
        chars.into_iter().zip(keep.iter().copied()).filter_map(|(ch, kept)| kept.then_some(ch)).collect();
    let out_cols: Vec<Option<usize>> =
        columns.iter().copied().zip(keep).filter_map(|(col, kept)| kept.then_some(col)).collect();
    (out_text, out_cols)
}

/// Reports whether a Ruby comment block belongs to YARD before a definition or holds a directive.
pub(crate) fn matches_block(lines: &[String], block: &[usize]) -> bool {
    let Some(first_line) = block.first().and_then(|&number| number.checked_sub(1)).and_then(|idx| lines.get(idx))
    else {
        return false;
    };
    if !first_line.trim_start().starts_with('#') {
        return false;
    }
    if block.iter().any(|&number| {
        number.checked_sub(1).and_then(|idx| lines.get(idx)).is_some_and(|line| directive_line_re().is_match(line))
    }) {
        return true;
    }
    let Some(&last) = block.last() else {
        return false;
    };
    let mut below = last;
    if let Some(line) = lines.get(below)
        && line.trim().is_empty()
    {
        below += 1;
    }
    lines.get(below).is_some_and(|line| definition_re().is_match(line))
}

/// Format reader for Ruby YARD doc comments.
pub(crate) struct Yard;

impl DocFormat for Yard {
    fn languages(&self) -> &'static [Language] {
        &[Language::Ruby]
    }

    fn markers(&self) -> &'static [&'static str] {
        &["#", "##"]
    }

    fn matches(&self, _style: DocStyle, lines: Option<&[String]>, block: Option<&[usize]>) -> bool {
        lines.zip(block).is_some_and(|(src_lines, blk)| matches_block(src_lines, blk))
    }

    fn dedent(&self) -> bool {
        true
    }

    fn read(&self, rows: &mut [Row], tags: &Tags, _style: DocStyle) {
        read_yard(rows, tags);
    }

    fn clean(&self, text: &str, columns: &[Option<usize>]) -> (String, Vec<Option<usize>>) {
        clean(text, columns)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, HashSet};

    use super::*;
    use crate::comments::classify::{Classified, NotProseReason, classify, mark_code, own_code_lines};
    use crate::comments::extract::{comments_of, language_of};

    fn row(number: usize, text: &str) -> Row {
        let cols = (0..text.chars().count()).map(Some).collect();
        Row::new(number, text.to_string(), cols, "#".to_string())
    }

    #[test]
    fn reads_yard_tags_directives_nested_regions_and_code() {
        let tags = Tags::default();
        let mut rows = vec![
            row(1, "Does a thing."),
            row(2, "@param opts [Hash{Symbol => Object}, nil] The options."),
            row(3, "@option opts [Boolean] :ssl (true) Whether to use SSL."),
            row(4, "@example Using it"),
            row(5, "  client.get(url)"),
            row(6, "@overload get(url)"),
            row(7, "  Gets the page."),
            row(8, "  @return [String] The text."),
            row(9, "@!parse [ruby]"),
            row(10, "  attr_reader :name"),
            row(11, "@since 1.0"),
        ];
        read_yard(&mut rows, &tags);

        assert_eq!(rows[1].role, Some(Role::Prose));
        assert_eq!(&rows[1].text[rows[1].start..], "The options.");
        assert_eq!(rows[2].role, Some(Role::Prose));
        assert_eq!(&rows[2].text[rows[2].start..], "Whether to use SSL.");

        assert_eq!(rows[3].role, Some(Role::Markup));
        assert_eq!(rows[4].role, Some(Role::Code));

        assert_eq!(rows[5].role, Some(Role::Markup));
        assert_eq!(rows[6].role, None);
        assert_eq!(rows[7].role, Some(Role::Prose));
        assert_eq!(&rows[7].text[rows[7].start..], "The text.");

        assert_eq!(rows[8].role, Some(Role::Code));
        assert_eq!(rows[9].role, Some(Role::Code));
        assert_eq!(rows[10].role, Some(Role::Markup));
    }

    #[test]
    fn cleans_yard_links_and_plus_code_with_unicode_columns() {
        let line = "See \u{03b1} {Client#get} and {Server the \u{03b2} server} or +foo_bar+ or `baz`, 2+3+4.";
        let cols: Vec<Option<usize>> = (0..line.chars().count()).map(Some).collect();
        let (cleaned, out_cols) = clean(line, &cols);
        assert_eq!(cleaned, "See \u{03b1} `Client#get` and the \u{03b2} server or `foo_bar` or `baz`, 2+3+4.");
        assert_eq!(out_cols.len(), cleaned.chars().count());
    }

    #[test]
    fn matches_yard_blocks_before_definitions_or_with_directives() {
        let lines_def = vec!["# Does it.".to_string(), String::new(), "private def f; end".to_string()];
        assert!(matches_block(&lines_def, &[1]));

        let lines_dir = vec!["# @!group Reading".to_string(), "x = 1".to_string()];
        assert!(matches_block(&lines_dir, &[1]));

        let lines_plain = vec!["# Just a comment.".to_string(), "x = 1".to_string()];
        assert!(!matches_block(&lines_plain, &[1]));
    }

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn read(text: &str, tags: &Tags, style: DocStyle) -> Result<Classified, Box<dyn std::error::Error>> {
        let mut comments = comments_of("a.rb", text).ok_or("missing comments")?;
        let lines: Vec<String> = text.lines().map(ToString::to_string).collect();
        let language = language_of("a.rb");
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

    fn doc(body: &str) -> String {
        let mut out = String::from("# Does a thing.\n#\n");
        for line in body.split('\n') {
            out.push_str(&format!("# {line}\n").replace("# \n", "#\n"));
        }
        out.push_str("def f; end\n");
        out
    }

    #[test]
    fn the_head_of_each_tag_is_not_prose_and_the_description_is() -> TestResult {
        let heads = [
            ("@param url [String] ", "The URL of the request."),
            ("@param [Integer] timeout ", "The time of the request."),
            ("@param opts [Hash{Symbol => Object}, nil] ", "The options of the request."),
            ("@param [Array<String>, nil] names ", "The names of the request."),
            ("@param name ", "The name."),
            ("@option opts [Boolean] :ssl (true) ", "Whether to use SSL."),
            ("@option opts [String] :name ", "The name."),
            ("@return [Array<String>] ", "The lines."),
            ("@return [Hash{Symbol => String}, nil] ", "The map."),
            ("@return ", "The lines."),
            ("@raise [ArgumentError] ", "If the value is no number."),
            ("@yield [name, value] ", "Gives each pair."),
            ("@yieldparam [String] name ", "The name of the pair."),
            ("@yieldreturn [Boolean] ", "Whether to go on."),
            ("@see Foo#bar ", "Another method."),
            ("@see https://example.com ", "The site."),
            ("@note ", "This is a note."),
            ("@todo ", "Do the thing."),
            ("@deprecated ", "Use another method."),
            ("@abstract ", "Subclasses implement it."),
            ("@attr [String] name ", "The name."),
        ];
        for (head, description) in heads {
            let text = doc(&format!("{head}{description}"));
            assert_eq!(
                prose_of(&text, &Tags::default(), DocStyle::default())?,
                owned(&["Does a thing.", description]),
                "{head}"
            );
        }
        Ok(())
    }

    #[test]
    fn a_tag_without_text_is_no_prose() -> TestResult {
        let text =
            doc("@return [Boolean]\n@raise [ArgumentError]\n@private\n@api private\n@since 1.0\n@author A. Name");
        assert_eq!(prose_of(&text, &Tags::default(), DocStyle::default())?, owned(&["Does a thing."]));
        Ok(())
    }

    #[test]
    fn a_tag_goes_over_its_indented_lines() -> TestResult {
        let tags = Tags::default();
        let text = doc("@param url [String] The URL of\n  the request.\n@return [String] The text of\n  the response.");
        assert_eq!(
            prose_of(&text, &tags, DocStyle::default())?,
            owned(&["Does a thing.", "The URL of\nthe request.", "The text of\nthe response."])
        );
        let text = doc("@param url [String]\n  The URL of the request.");
        assert_eq!(prose_of(&text, &tags, DocStyle::default())?, owned(&["Does a thing.", "The URL of the request."]));
        let text = doc("@param url\n  [String] The URL of the request.");
        assert_eq!(
            prose_of(&text, &tags, DocStyle::default())?,
            owned(&["Does a thing.", "[String] The URL of the request."])
        );
        Ok(())
    }

    #[test]
    fn a_line_of_a_tag_with_many_indented_lines_is_no_code() -> TestResult {
        let text = doc("@param url [String] The URL.\n      It has a long indent.\n\n      So has this paragraph.");
        assert_eq!(
            prose_of(&text, &Tags::default(), DocStyle::default())?,
            owned(&["Does a thing.", "The URL.\nIt has a long indent.\n\nSo has this paragraph."])
        );
        Ok(())
    }

    #[test]
    fn the_body_of_an_example_is_code() -> TestResult {
        let tags = Tags::default();
        let text =
            doc("@example Using it\n  client.get(url)\n  puts client.body\n\n  puts 1\n@return [String] The text.");
        assert_eq!(prose_of(&text, &tags, DocStyle::default())?, owned(&["Does a thing.", "The text."]));
        let text = doc("@example\n  client.get(url)\n@note A note.");
        assert_eq!(prose_of(&text, &tags, DocStyle::default())?, owned(&["Does a thing.", "A note."]));
        Ok(())
    }

    #[test]
    fn an_overload_and_a_directive_hold_a_docstring_of_their_own() -> TestResult {
        let text =
            doc("@overload get(url)\n  Gets the page.\n  @param url [String] The URL.\n  @return [String] The text.\n\
             @!attribute [r] name\n  The name of the thing.\n  @return [String] The text of the name.");
        assert_eq!(
            prose_of(&text, &Tags::default(), DocStyle::default())?,
            owned(&[
                "Does a thing.",
                "Gets the page.",
                "The URL.",
                "The text.",
                "The name of the thing.",
                "The text of the name.",
            ])
        );
        Ok(())
    }

    #[test]
    fn a_directive_comment_is_read_without_a_definition() -> TestResult {
        let tags = Tags::default();
        let text = "# @!method run(count)\n#   Runs it count times.\n#   @return [Integer] The result.\nbind :run\n";
        assert_eq!(prose_of(text, &tags, DocStyle::default())?, owned(&["Runs it count times.", "The result."]));
        let text = "# @!group Reading\n\nx = 1\n";
        assert_eq!(prose_of(text, &tags, DocStyle::default())?, Vec::<String>::new());
        Ok(())
    }

    #[test]
    fn the_names_of_a_group_and_a_scope_are_no_prose() -> TestResult {
        let text = "# @!group Reading the page\n# @!scope class\n# @!visibility private\n# @!endgroup\ndef f; end\n";
        assert_eq!(prose_of(text, &Tags::default(), DocStyle::default())?, Vec::<String>::new());
        Ok(())
    }

    #[test]
    fn a_link_and_code_are_marked_for_markdown() -> TestResult {
        let tags = Tags::default();
        let text = doc("See {Client#get} and {Server the server} or +foo_bar+ or `baz_qux`, 2+3+4.");
        assert_eq!(
            prose_of(&text, &tags, DocStyle::default())?,
            owned(&["Does a thing.\n\nSee `Client#get` and the server or `foo_bar` or `baz_qux`, 2+3+4."])
        );
        let text = doc("@return [String] The {Client} text.");
        assert_eq!(prose_of(&text, &tags, DocStyle::default())?, owned(&["Does a thing.", "The `Client` text."]));
        Ok(())
    }

    #[test]
    fn the_comment_before_a_definition_is_a_doc_comment() -> TestResult {
        let tags = Tags::default();
        for code in [
            "def f; end",
            "def self.f; end",
            "class A; end",
            "module A; end",
            "attr_reader :a",
            "attr_accessor :a, :b",
            "private def f; end",
            "A_CONSTANT = 1",
            "alias_method :a, :b",
            "alias a b",
        ] {
            let text = format!("# Does it.\n# @param url [String] The URL.\n{code}\n");
            assert_eq!(prose_of(&text, &tags, DocStyle::default())?, owned(&["Does it.", "The URL."]), "{code}");
        }
        let text = "# Does it.\n# @param url [String] The URL.\n\ndef f; end\n";
        assert_eq!(prose_of(text, &tags, DocStyle::default())?, owned(&["Does it.", "The URL."]));
        Ok(())
    }

    #[test]
    fn another_comment_is_read_as_a_comment() -> TestResult {
        let tags = Tags::default();
        for code in ["x = 1", "puts 1", "if x", "\n\ndef f; end"] {
            let text = format!("# Does it.\n# @param url [String] The URL.\n{code}\n");
            assert_eq!(
                prose_of(&text, &tags, DocStyle::default())?,
                owned(&["Does it.\n@param url [String] The URL."]),
                "{code:?}"
            );
        }
        let text = "x = 1 # @param url [String] The URL.\n";
        assert_eq!(prose_of(text, &tags, DocStyle::default())?, owned(&["@param url [String] The URL."]));
        Ok(())
    }

    #[test]
    fn the_code_of_markdown_in_a_description_is_code() -> TestResult {
        let text = "# Does it.\n#\n# ```ruby\n# client.get(url)\n# ```\n#\n#     puts client.body\n#\n# Then it ends.\n\
                    def f; end\n";
        assert_eq!(prose_of(text, &Tags::default(), DocStyle::default())?, owned(&["Does it.", "Then it ends."]));
        Ok(())
    }

    #[test]
    fn an_indent_in_a_list_is_no_code() -> TestResult {
        let text = "# Does it:\n#\n# - one thing\n#\n#     and its second paragraph.\ndef f; end\n";
        let classified = read(text, &Tags::default(), DocStyle::default())?;
        let prose: Vec<String> = classified.segments.iter().map(|segment| segment.text().trim().to_string()).collect();
        assert_eq!(prose, owned(&["Does it:\n\n- one thing"]));
        assert_eq!(classified.not_prose, BTreeMap::from([(5, NotProseReason::Aligned)]));
        Ok(())
    }

    #[test]
    fn the_tags_of_the_project_stay_on_top_of_the_format() -> TestResult {
        let text = doc("@contract x > 0\n@guide Notes The guide.\n@param url [String] The URL.");
        let style = DocStyle::default();
        let project = tags(&["contract"], &["guide"]);
        assert_eq!(prose_of(&text, &project, style)?, owned(&["Does a thing.", "Notes The guide.", "The URL."]));
        let project = tags(&["param"], &[]);
        assert_eq!(prose_of(&doc("@param url [String] The URL."), &project, style)?, owned(&["Does a thing."]));
        let project = tags(&[], &["Returns:"]);
        let text = doc("Returns: The value.\n@param url [String] The URL.");
        assert_eq!(prose_of(&text, &project, style)?, owned(&["Does a thing.", "The value.", "The URL."]));
        Ok(())
    }

    #[test]
    fn a_fence_in_the_lines_of_a_tag_is_code() -> TestResult {
        let text = "# Does it.\n#\n# @note A note:\n#   ```ruby\n#   f(1)\n#   ```\n#   Then it ends.\ndef f; end\n";
        assert_eq!(
            prose_of(text, &Tags::default(), DocStyle::default())?,
            owned(&["Does it.", "A note:", "Then it ends."])
        );
        Ok(())
    }

    #[test]
    fn an_indent_in_a_tag_is_no_code_in_rdoc_and_in_markdown() -> TestResult {
        let text = "# Does it.\n#\n# @param x [Integer] A number.\n#\n#       Its second paragraph.\ndef f(x); end\n";
        assert_eq!(
            prose_of(text, &Tags::default(), DocStyle::default())?,
            owned(&["Does it.", "A number.\n\nIts second paragraph."])
        );
        Ok(())
    }

    #[test]
    fn yard_reads_rdoc_so_an_indent_of_one_to_three_spaces_after_a_blank_line_is_code() -> TestResult {
        let tags = Tags::default();
        for indent in 1..=4 {
            let text = format!("# Does it:\n#\n#{}f(1)\n#\n# Then it ends.\ndef f; end\n", " ".repeat(indent + 1));
            assert_eq!(
                prose_of(&text, &tags, DocStyle::default())?,
                owned(&["Does it:", "Then it ends."]),
                "indent {indent}"
            );
        }
        let text = "# Does it:\n#   f(1)\n#\n# Then it ends.\ndef f; end\n";
        assert_eq!(prose_of(text, &tags, DocStyle::default())?, owned(&["Does it:", "Then it ends."]));
        assert_eq!(read(text, &tags, DocStyle::default())?.not_prose, BTreeMap::from([(2, NotProseReason::Aligned)]));
        Ok(())
    }
}
