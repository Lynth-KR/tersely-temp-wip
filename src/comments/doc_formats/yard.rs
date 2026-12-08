// SPDX-License-Identifier: MIT
//! This module reads YARD doc comments in Ruby.

use std::ops::Range;
use std::sync::LazyLock;

use fancy_regex::Regex as FancyRegex;
use regex::Regex;

use crate::comments::doc_formats::commonmark::MarkdownCode;
use crate::comments::doc_formats::inline::{Edit, in_span, skip_spaces, skip_word};
use crate::comments::doc_formats::{DocFormat, DocStyle, Edited, Role, Row, mark_continuation, mark_head};
use crate::comments::extract::Language;
use crate::text::Tags;

const TYPES_OPEN: &str = "[({<";
const TYPES_CLOSE: &str = ">})]";

/// The kind of a YARD tag name sets how the reader treats the rows of the tag.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Shape {
    /// This variant represents a tag with types and a name, as for `param`, `attr` and the like.
    TypesAndName,
    /// This variant represents a tag with types, as for `return`, `raise` and the like.
    Types,
    /// This variant represents a tag whose text follows at once, as for `note`, `todo` and the like.
    Text,
    Option,
    See,
    /// This variant represents the directive `parse`, whose body is code.
    Parse,
    Example,
    /// The tags of this kind hold nested tags: `attribute`, `macro` and `method`.
    Nested,
    Overload,
    /// This variant represents a directive with no body, as for `group`, `scope` and the like.
    Line,
}

impl Shape {
    fn of(name: &str) -> Option<Self> {
        match name {
            "param" | "attr" | "attr_reader" | "attr_writer" | "yieldparam" => Some(Self::TypesAndName),
            "return" | "raise" | "yield" | "yieldreturn" => Some(Self::Types),
            "abstract" | "deprecated" | "note" | "todo" => Some(Self::Text),
            "option" => Some(Self::Option),
            "see" => Some(Self::See),
            "parse" => Some(Self::Parse),
            "example" => Some(Self::Example),
            "attribute" | "macro" | "method" => Some(Self::Nested),
            "overload" => Some(Self::Overload),
            "endgroup" | "group" | "scope" | "visibility" => Some(Self::Line),
            _ => None,
        }
    }

    /// Reports whether the tag is a directive without the `!` that marks a directive.
    fn is_old_directive(self) -> bool {
        matches!(self, Self::Nested | Self::Line)
    }
}

static META_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"\A@(!)?((?:\w\.?)+)"));

static LINK_RE: LazyLock<FancyRegex> =
    LazyLock::new(|| crate::compile_fancy_regex(r"\{(?!\})([^\s{}]+)(?:\s+([^{}]*?\S))?\}"));

static CODE_PLUS_RE: LazyLock<FancyRegex> =
    LazyLock::new(|| crate::compile_fancy_regex(r"(?<![\w+])\+(?=[^\s+])([^+\n]*?[^\s+]|[^\s+])\+(?![\w+])"));

/// This regex matches a backtick span, and a backtick without a closing one opens a span to the end of the line.
/// `UNIT_RE` in `text/mod.rs` reads a line the same way, so the text after a stray backtick stays as it is.
static SPAN_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"`[^`]*`?"));

static METHOD_NAME_RE: LazyLock<Regex> = LazyLock::new(|| {
    crate::compile_regex(r"\A(?:[a-zA-Z_]\w*[!?=]?|\[\]=?|\*\*|[-+~]@?|[/%&|^`]|<[<=]?>?|>[>=]?|===?|=~|![~=]?)")
});

static SINGLE_QUOTED_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"\A'.+?'"));

static DOUBLE_QUOTED_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r#"\A".+?""#));

static DEFINITION_RE: LazyLock<Regex> = LazyLock::new(|| {
    crate::compile_regex(
        r"\A\s*(?:(?:private|protected|public|module_function)\s+)?(?:(?:def|class|module|attr_reader|attr_writer|attr_accessor|attr|alias_method|alias)\b|[A-Z]\w*\s*(?:\|\|)?=[^=~])",
    )
});

static DIRECTIVE_LINE_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"\A\s*#+ ?@!(?:\w\.?)+(?:\s|\z)"));

/// This struct holds where a list of types ends, and whether text comes before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct TypesHead {
    has_before: bool,
    end: usize,
}

fn scan_types(text: &str, opening: &str, closing: &str) -> Option<TypesHead> {
    let mut has_before = false;
    let mut has_item = false;
    let mut level: isize = 0;
    let mut seen_space = false;
    let mut last: Option<char> = None;
    let mut index = 0usize;

    while let Some(ch) = text[index..].chars().next() {
        if ch == '"' || ch == '\'' {
            let quoted =
                if ch == '"' { DOUBLE_QUOTED_RE.find(&text[index..]) } else { SINGLE_QUOTED_RE.find(&text[index..]) };
            if let Some(m) = quoted {
                has_item = true;
                index += m.end();
                continue;
            }
        }
        if level > 0
            && ch == '#'
            && let Some(method) = METHOD_NAME_RE.find(&text[index + 1..])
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
            // The `>` of `=>`, as in `Hash{Symbol => Object}`, closes no level.
            // So the types do not end inside the braces.
            if !(last == Some('=') && ch == '>') {
                level -= 1;
            }
            if level == 0 {
                return has_item.then_some(TypesHead { has_before, end: index + ch.len_utf8() });
            }
            has_item = true;
        } else if ch == ',' && level == 1 {
            has_item = true;
        } else if !ch.is_whitespace() && level == 0 {
            if seen_space && !has_item {
                return None;
            }
            has_before = true;
        } else if (ch == ' ' || ch == '\t') && level == 0 && has_before {
            seen_space = true;
        } else if level >= 1 {
            has_item = true;
        } else if level == 0 && ch == '\n' {
            return has_item.then_some(TypesHead { has_before, end: index + ch.len_utf8() });
        }
        last = Some(ch);
        index += ch.len_utf8();
    }
    None
}

fn types_head(text: &str, named: bool) -> Option<usize> {
    let found = scan_types(text, TYPES_OPEN, TYPES_CLOSE);
    let mut offset = found.map_or(0, |head| head.end);
    if found.is_some_and(|head| head.has_before) {
        return if named { Some(skip_spaces(text, offset)) } else { None };
    }
    if named {
        offset = skip_word(text, offset);
    }
    Some(skip_spaces(text, offset))
}

fn option_head(text: &str) -> usize {
    let offset = skip_word(text, 0);
    let rest = &text[offset..];
    let found = scan_types(rest, "[{<", "]}>");
    let mut start = found.map_or(0, |head| head.end);
    if !found.is_some_and(|head| head.has_before) {
        start = skip_word(rest, start);
    }
    start = skip_spaces(rest, start);
    if rest[start..].starts_with('(')
        && let Some(head) = scan_types(&rest[start..], "(", ")")
    {
        start = skip_spaces(rest, start + head.end);
    }
    offset + start
}

fn head_offset(shape: Option<Shape>, text: &str) -> Option<usize> {
    match shape? {
        Shape::TypesAndName => types_head(text, true),
        Shape::Types => types_head(text, false),
        Shape::Option => Some(option_head(text)),
        Shape::See => Some(skip_spaces(text, skip_word(text, 0))),
        Shape::Text => Some(skip_spaces(text, 0)),
        _ => None,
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
    /// This field says whether a tag of the project has this name, so that the reader leaves the rows of the tag alone.
    project: bool,
    shape: Option<Shape>,
    end: usize,
}

fn match_meta(row: &Row, base: usize, tags: &Tags) -> Option<MetaMatch> {
    if row.blank() || row.indent() != base || row.role.is_some() {
        return None;
    }
    let rest = &row.text[base..];
    let caps = META_RE.captures(rest)?;
    let m = caps.get(0)?;
    if !rest[m.end()..].is_empty() && !rest[m.end()..].starts_with(char::is_whitespace) {
        return None;
    }
    let name = caps.get(2)?.as_str();
    Some(MetaMatch {
        has_bang: caps.get(1).is_some(),
        project: tags.contains(name),
        shape: Shape::of(name),
        end: base + m.end(),
    })
}

fn read_region(rows: &mut [Row], base: usize, tags: &Tags) {
    // RDoc reads a block indented by one space or more as verbatim, where Markdown asks for four.
    let mut code = MarkdownCode::plain().indent(1).margin_from_first_row();
    let mut index = 0usize;
    while index < rows.len() {
        let Some(found) = match_meta(&rows[index], base, tags) else {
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
    if found.project {
        return;
    }
    let directive = found.has_bang || found.shape.is_some_and(Shape::is_old_directive);
    match found.shape {
        Some(Shape::Parse) if found.has_bang => {
            for later in &mut rows[index..end] {
                later.code();
            }
        }
        Some(Shape::Example) if !directive => {
            rows[index].tag_markup();
            for later in &mut rows[index + 1..end] {
                later.code();
            }
        }
        Some(shape @ (Shape::Nested | Shape::Overload | Shape::Line)) => {
            rows[index].tag_markup();
            if shape != Shape::Line
                && (directive || shape == Shape::Overload)
                && let Some(sub_base) =
                    rows[index + 1..end].iter().filter(|later| !later.blank()).map(Row::indent).min()
            {
                read_region(&mut rows[index + 1..end], sub_base, tags);
            }
        }
        shape if !directive => {
            let first = rows[index].text[found.end..].trim_start_matches([' ', '\t']);
            let tag_end = rows[index].text.len() - first.len();
            let typed = matches!(shape, Some(Shape::Types | Shape::TypesAndName));
            let found_head = mark_head(rows, index, end, tag_end, |text| match head_offset(shape, text) {
                // The reader finds no head for such a tag, so its whole text stays prose and keeps its description.
                None if typed => Some(0),
                offset => offset,
            });
            if found_head {
                mark_continuation(&mut rows[index + 1..end], Some(code));
            } else {
                rows[index].tag_markup();
            }
        }
        _ => rows[index].tag_markup(),
    }
}

/// Classifies each row of a YARD doc comment as prose, markup, or code.
fn read_yard(rows: &mut [Row], tags: &Tags) {
    read_region(rows, 0, tags);
}

/// This enum holds the edits of `clean_yard`.
enum YardEdit {
    /// This edit drops the bytes of the range.
    Drop(Range<usize>),
    /// This edit turns the byte at the index into a backtick.
    Tick(usize),
}

impl YardEdit {
    /// Orders the edits by place, and a drop before a tick at the same place.
    fn key(&self) -> (usize, bool) {
        match self {
            Self::Drop(range) => (range.start, false),
            Self::Tick(at) => (*at, true),
        }
    }
}

/// Rewrites YARD `{Name}`, `{Name text}`, and `+code+` inline spans into Markdown spans.
fn clean_yard(text: &str, columns: &[Option<u32>]) -> Option<Edited> {
    let spans: Vec<(usize, usize)> = SPAN_RE.find_iter(text).map(|m| (m.start(), m.end())).collect();
    let mut edits: Vec<YardEdit> = Vec::new();
    for caps in LINK_RE.captures_iter(text).flatten() {
        let Some(m) = caps.get(0) else {
            continue;
        };
        if in_span(&spans, m.start()) {
            continue;
        }
        if let Some(label) = caps.get(2) {
            edits.push(YardEdit::Drop(m.start()..label.start()));
            edits.push(YardEdit::Drop(m.end() - 1..m.end()));
        } else {
            edits.push(YardEdit::Tick(m.start()));
            edits.push(YardEdit::Tick(m.end() - 1));
        }
    }
    for m in CODE_PLUS_RE.find_iter(text).flatten() {
        if !in_span(&spans, m.start()) {
            edits.push(YardEdit::Tick(m.start()));
            edits.push(YardEdit::Tick(m.end() - 1));
        }
    }
    // A link and a `+code+` span can overlap, and a dropped character stays dropped.
    edits.sort_by_key(YardEdit::key);
    let mut edit = Edit::new(text, columns);
    for item in edits {
        match item {
            YardEdit::Drop(range) => {
                edit.keep(range.start);
                edit.drop(range.end);
            }
            YardEdit::Tick(at) if at >= edit.cursor() => edit.swap(at, "`"),
            YardEdit::Tick(_) => {}
        }
    }
    edit.done()
}

/// Reports whether a Ruby comment block belongs to YARD before a definition or holds a directive.
fn matches_block(lines: &[String], block: &[usize]) -> bool {
    let Some(first_line) = block.first().and_then(|&number| number.checked_sub(1)).and_then(|idx| lines.get(idx))
    else {
        return false;
    };
    if !first_line.trim_start().starts_with('#') {
        return false;
    }
    if block.iter().any(|&number| {
        number.checked_sub(1).and_then(|idx| lines.get(idx)).is_some_and(|line| DIRECTIVE_LINE_RE.is_match(line))
    }) {
        return true;
    }
    let Some(&last) = block.last() else {
        return false;
    };
    let mut below = last;
    // YARD looks for the comment of a definition on the two lines above it, so one blank line can stand between them.
    // The rule is in `ruby_parser.rb` of YARD 0.9.46.
    if let Some(line) = lines.get(below)
        && line.trim().is_empty()
    {
        below += 1;
    }
    lines.get(below).is_some_and(|line| DEFINITION_RE.is_match(line))
}

pub(crate) struct Yard;

impl DocFormat for Yard {
    fn languages(&self) -> &'static [Language] {
        &[Language::Ruby]
    }

    fn markers(&self) -> &'static [&'static str] {
        &["#", "##"]
    }

    fn matches(&self, _style: DocStyle, lines: &[String], block: &[usize]) -> bool {
        matches_block(lines, block)
    }

    fn dedent(&self) -> bool {
        true
    }

    fn read(&self, rows: &mut [Row], tags: &Tags, _style: DocStyle) {
        read_yard(rows, tags);
    }

    fn clean(&self, text: &str, columns: &[Option<u32>]) -> Option<Edited> {
        clean_yard(text, columns)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use super::*;
    use crate::comments::classify::{Classified, NotProseReason, classify, mark_code, own_code_lines};
    use crate::comments::doc_formats::testing::applied;
    use crate::comments::extract::{comments_of, language_of};
    use crate::document::places_of;

    fn row(number: usize, text: &str) -> Row {
        let cols = places_of(text, 0);
        Row::new(number, text.to_string(), cols, "#")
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
        let cols = places_of(line, 0);
        let (cleaned, out_cols) = applied(clean_yard, line, &cols);
        assert_eq!(cleaned, "See \u{03b1} `Client#get` and the \u{03b2} server or `foo_bar` or `baz`, 2+3+4.");
        assert_eq!(out_cols.len(), cleaned.len());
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

    #[test]
    fn a_stray_quote_at_the_end_of_a_row_skips_nothing_of_the_next_row() {
        // The quote on the first row closes nothing, and `'a]'` on the next row holds a bracket that is no closer.
        let text = "[Foo, '\n 'a]' x] n";
        assert_eq!(
            scan_types(text, TYPES_OPEN, TYPES_CLOSE),
            Some(TypesHead { has_before: false, end: text.find("] n").map_or(0, |at| at + 1) })
        );
    }

    #[test]
    fn a_tag_name_ends_at_a_space_or_at_the_end_of_the_row() {
        let tags = Tags::default();
        let end_of = |text: &str| match_meta(&row(1, text), 0, &tags).map(|found| found.end);
        assert_eq!(end_of("@param x"), Some(6));
        assert_eq!(end_of("@param"), Some(6));
        assert_eq!(end_of("@a.b.c x"), Some(6));
        assert_eq!(end_of("@a..b x"), None);
        assert_eq!(end_of("@param: x"), None);
    }

    #[test]
    fn a_backtick_without_a_closing_one_hides_the_rest_of_the_line_from_the_cleaning() {
        let cleaned = |line: &str| applied(clean_yard, line, &places_of(line, 0)).0;
        assert_eq!(cleaned("A `stray tick and {Foo} and +bar+."), "A `stray tick and {Foo} and +bar+.");
        assert_eq!(cleaned("A `closed` tick and {Foo} and +bar+."), "A `closed` tick and `Foo` and `bar`.");
    }
}
