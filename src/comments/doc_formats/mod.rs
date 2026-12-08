// SPDX-License-Identifier: MIT
//! Doc comment format readers and shared row types.

pub(crate) mod commonmark;
pub(crate) mod csharp;
pub(crate) mod dart;
pub(crate) mod docstring;
pub(crate) mod doxygen;
pub(crate) mod go;
pub(crate) mod inline;
pub(crate) mod javadoc;
pub(crate) mod jsdoc;
pub(crate) mod kdoc;
pub(crate) mod ldoc;
pub(crate) mod luacats;
pub(crate) mod rust;
pub(crate) mod scaladoc;
pub(crate) mod swift;
pub(crate) mod yard;

use serde::Serialize;

use crate::comments::extract::Language;
use crate::text::Tags;

pub(crate) use csharp::CSharpDoc;
pub(crate) use dart::DartDoc;
pub(crate) use docstring::Docstring;
pub(crate) use doxygen::Doxygen;
pub(crate) use go::GoDoc;
pub(crate) use javadoc::{Javadoc, JavadocMarkdown};
pub(crate) use jsdoc::JsDoc;
pub(crate) use kdoc::KDoc;
pub(crate) use ldoc::LDoc;
pub(crate) use luacats::LuaCats;
pub(crate) use rust::RustDoc;
pub(crate) use scaladoc::Scaladoc;
pub(crate) use swift::SwiftDoc;
pub(crate) use yard::Yard;

/// Style of Python docstrings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum DocstringStyle {
    #[default]
    Google,
    Numpy,
    Sphinx,
}

impl DocstringStyle {
    /// Lists every style in the order that the configuration message shows.
    pub(crate) const ALL: [Self; 3] = [Self::Google, Self::Numpy, Self::Sphinx];

    /// Returns the name of the style in the configuration.
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Google => "google",
            Self::Numpy => "numpy",
            Self::Sphinx => "sphinx",
        }
    }

    /// Returns the style that `name` names.
    pub(crate) fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|style| style.name() == name)
    }
}

/// Style of Lua doc comments.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum LuaDocStyle {
    #[default]
    LuaCats,
    LDoc,
}

impl LuaDocStyle {
    /// Lists every style in the order that the configuration message shows.
    pub(crate) const ALL: [Self; 2] = [Self::LuaCats, Self::LDoc];

    /// Returns the name of the style in the configuration.
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::LuaCats => "luacats",
            Self::LDoc => "ldoc",
        }
    }

    /// Returns the style that `name` names.
    pub(crate) fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|style| style.name() == name)
    }
}

/// Doc comment dialect selections passed to format readers without coupling to full `Config`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct DocStyle {
    pub(crate) docstring: DocstringStyle,
    pub(crate) lua_doc: LuaDocStyle,
}

/// Role of one doc comment line after format classification.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Role {
    Prose,
    Markup,
    Code,
}

/// One line of a doc comment without the indent of the comment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Row {
    pub(crate) number: usize,
    pub(crate) text: String,
    pub(crate) columns: Vec<Option<usize>>,
    pub(crate) marker: String,
    pub(crate) role: Option<Role>,
    /// UTF-8 byte index in `text` where prose starts when the line opens with markup.
    pub(crate) start: usize,
    pub(crate) begin: bool,
    pub(crate) tagged: bool,
    pub(crate) explicit: bool,
}

impl Row {
    /// Creates a row with default unset role and flags.
    #[cfg(test)]
    pub(crate) fn new(number: usize, text: String, columns: Vec<Option<usize>>, marker: String) -> Self {
        Self { number, text, columns, marker, role: None, start: 0, begin: false, tagged: false, explicit: false }
    }

    /// Reports whether the line holds only whitespace.
    pub(crate) fn blank(&self) -> bool {
        self.text.trim().is_empty()
    }

    /// Counts leading whitespace characters in `text`.
    pub(crate) fn indent(&self) -> usize {
        self.text.chars().take_while(|c| c.is_whitespace()).count()
    }

    /// Sets the role, byte start offset, and segment flags on this row.
    pub(crate) fn decide(&mut self, role: Role, start: usize, begin: bool, tagged: bool) {
        self.role = Some(role);
        self.start = start;
        self.begin = begin;
        self.tagged = tagged;
    }

    /// Slices `text` and `columns` from `self.start`, converting byte offset to character index.
    #[cfg(test)]
    pub(crate) fn apply_start(&self) -> (&str, &[Option<usize>]) {
        let byte_start = self.start.min(self.text.len());
        let char_start = byte_to_char_idx(&self.text, byte_start).min(self.columns.len());
        (&self.text[byte_start..], &self.columns[char_start..])
    }

    /// Drops `count` leading characters from `text` and `columns`.
    pub(crate) fn trim_leading_chars(&mut self, count: usize) {
        if count == 0 {
            return;
        }
        let byte_off = char_to_byte_idx(&self.text, count);
        self.text.drain(..byte_off);
        self.columns.drain(..count.min(self.columns.len()));
    }
}

/// Converts a UTF-8 byte index in `text` to a Unicode character index.
pub(crate) fn byte_to_char_idx(text: &str, byte_idx: usize) -> usize {
    text[..byte_idx].chars().count()
}

/// Converts a Unicode character index in `text` to a UTF-8 byte index.
pub(crate) fn char_to_byte_idx(text: &str, char_idx: usize) -> usize {
    text.char_indices().nth(char_idx).map_or(text.len(), |(byte_idx, _)| byte_idx)
}

/// Returns owned copies of `text` and `columns` without edits.
pub(crate) fn keep(text: &str, columns: &[Option<usize>]) -> (String, Vec<Option<usize>>) {
    (text.to_string(), columns.to_vec())
}

/// Contract implemented by every doc comment format in `DOC_FORMATS`.
pub(crate) trait DocFormat: Sync {
    /// Returns the source languages handled by this format.
    fn languages(&self) -> &'static [Language];

    /// Returns the comment delimiters handled by this format.
    fn markers(&self) -> &'static [&'static str];

    /// Reports whether this format handles the comment block under `style`.
    fn matches(&self, _style: DocStyle, _lines: &[String], _block: &[usize]) -> bool {
        true
    }

    /// Reports whether blocks of this format strip common leading indentation.
    fn dedent(&self) -> bool {
        false
    }

    /// Reports whether this format classifies fenced and inline code itself.
    fn own_code(&self) -> bool {
        true
    }

    /// Reports whether a line with `marker` joins a block that opened with `first`.
    fn joins(&self, _first: &str, _marker: &str, _style: DocStyle) -> bool {
        false
    }

    /// Classifies each row of one doc comment block using `tags` and `style`.
    fn read(&self, rows: &mut [Row], tags: &Tags, style: DocStyle);

    /// Removes inline markup from prose and keeps source column mappings aligned.
    fn clean(&self, text: &str, columns: &[Option<usize>]) -> (String, Vec<Option<usize>>) {
        keep(text, columns)
    }
}

/// Ordered registry of all built-in doc comment format readers.
pub(crate) static DOC_FORMATS: &[&dyn DocFormat] = &[
    &Docstring,
    &JsDoc,
    &Doxygen,
    &Javadoc,
    &JavadocMarkdown,
    &KDoc,
    &Scaladoc,
    &RustDoc,
    &GoDoc,
    &DartDoc,
    &SwiftDoc,
    &CSharpDoc,
    &Yard,
    &LuaCats,
    &LDoc,
];

/// Returns the doc comment format reader matching `language`, `marker`, and `style`.
pub(crate) fn reader_for(
    language: Option<Language>,
    marker: &str,
    style: DocStyle,
    lines: &[String],
    block: &[usize],
) -> Option<&'static dyn DocFormat> {
    let lang = language?;
    DOC_FORMATS.iter().copied().find(|fmt| {
        fmt.languages().contains(&lang) && fmt.markers().contains(&marker) && fmt.matches(style, lines, block)
    })
}

/// Reports whether a line with `marker` continues a block that opened with `first`.
pub(crate) fn block_joins(language: Option<Language>, first: &str, marker: &str, style: DocStyle) -> bool {
    let Some(lang) = language else {
        return false;
    };
    DOC_FORMATS.iter().any(|fmt| fmt.languages().contains(&lang) && fmt.joins(first, marker, style))
}

/// Replaces UTF-8 byte spans in `row.text` and updates `row.columns` in reverse order.
pub(crate) fn splice(row: &mut Row, edits: &[(usize, usize, String, Vec<Option<usize>>)]) {
    let mut ordered: Vec<&(usize, usize, String, Vec<Option<usize>>)> = edits.iter().collect();
    ordered.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    for &(start, end, ref text, ref cols) in ordered {
        let c_start = byte_to_char_idx(&row.text, start);
        let c_end = byte_to_char_idx(&row.text, end);
        row.text.replace_range(start..end, text);
        row.columns.splice(c_start..c_end, cols.iter().copied());
    }
}

/// Returns the line index and UTF-8 byte offset of `offset` in `texts` joined by newlines.
fn locate(texts: &[&str], mut offset: usize) -> (usize, usize) {
    for (index, text) in texts.iter().enumerate() {
        if offset <= text.len() {
            return (index, offset);
        }
        offset -= text.len() + 1;
    }
    let last = texts.len().saturating_sub(1);
    (last, texts.last().map_or(0, |t| t.len()))
}

/// Decides the rows of a tag head and returns whether `find` found its end.
/// The text of the tag is `rows[index]` after `tag_end` and the rows up to `end`, joined by newlines.
/// `find` returns the byte offset in that text where the head ends.
pub(crate) fn mark_head(
    rows: &mut [Row],
    index: usize,
    end: usize,
    tag_end: usize,
    find: impl FnOnce(&str) -> Option<usize>,
) -> bool {
    let (line, mut column) = {
        let texts: Vec<&str> = std::iter::once(&rows[index].text[tag_end..])
            .chain(rows[index + 1..end].iter().map(|row| row.text.as_str()))
            .collect();
        let Some(offset) = find(&texts.join("\n")) else {
            return false;
        };
        locate(&texts, offset)
    };
    if line == 0 {
        column += tag_end;
    }
    for head in &mut rows[index..index + line] {
        head.decide(Role::Markup, 0, false, true);
    }
    let last = &mut rows[index + line];
    if last.text[column..].trim().is_empty() {
        last.decide(Role::Markup, 0, false, true);
    } else {
        last.decide(Role::Prose, column, true, true);
    }
    true
}

/// Decides lines after the head of a tag, marking fenced Markdown code when `code` exists.
pub(crate) fn mark_continuation(rows: &mut [Row], mut code: Option<&mut commonmark::MarkdownCode<'_>>) {
    for row in rows.iter_mut() {
        if row.role.is_some() {
            continue;
        }
        if let Some(ref mut mc) = code
            && mc.reads(row, false)
        {
            row.role = Some(Role::Code);
        } else if !row.blank() {
            row.decide(Role::Prose, 0, false, true);
        }
    }
}

/// Helpers that read a source text through the whole comment pipeline for the tests of the readers.
#[cfg(test)]
pub(crate) mod testing {
    use std::collections::{BTreeMap, HashSet};

    use crate::comments::classify::{Classified, NotProseReason, classify, mark_code, own_code_lines};
    use crate::comments::doc_formats::DocStyle;
    use crate::comments::extract::{comments_of, language_of};
    use crate::document::splitlines;
    use crate::text::Tags;

    pub(crate) type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

    /// Returns the tags of a project from its line tags and its paragraph tags.
    pub(crate) fn tags_of(line: &[&str], paragraph: &[&str]) -> Tags {
        Tags::new(line.iter().copied(), paragraph.iter().copied())
    }

    /// Classifies the comments of `text` as the file `name` under `tags`.
    pub(crate) fn read(name: &str, text: &str, tags: &Tags) -> TestResult<Classified> {
        let mut comments = comments_of(name, text).ok_or_else(|| format!("no comments in {name}"))?;
        let lines: Vec<String> = splitlines(text).into_iter().map(str::to_string).collect();
        let language = language_of(name);
        let style = DocStyle::default();
        let own = own_code_lines(&lines, &comments, language, style);
        mark_code(&mut comments, &own);
        Ok(classify(&lines, &comments, &HashSet::new(), tags, language, style))
    }

    /// Returns the text of each prose segment with its surrounding whitespace trimmed.
    pub(crate) fn prose_of(name: &str, text: &str, tags: &Tags) -> TestResult<Vec<String>> {
        Ok(read(name, text, tags)?.segments.iter().map(|segment| segment.text().trim().to_string()).collect())
    }

    /// Returns the reason of each line that is no prose.
    pub(crate) fn reasons_of(name: &str, text: &str, tags: &Tags) -> TestResult<BTreeMap<usize, NotProseReason>> {
        Ok(read(name, text, tags)?.not_prose)
    }

    /// Joins `lines` into a doc comment of `style`: `///`, `//!`, `/**` or `/*!`.
    pub(crate) fn block(style: &str, lines: &[&str]) -> String {
        if style == "///" || style == "//!" {
            return lines.iter().map(|line| format!("{style} {line}").trim_end().to_string() + "\n").collect();
        }
        let body: String = lines.iter().map(|line| format!(" * {line}").trim_end().to_string() + "\n").collect();
        format!("{style}\n{body} */\n")
    }
}

#[cfg(test)]
mod tests {
    use regex::Regex;

    use std::collections::BTreeMap;

    use super::testing::{TestResult, prose_of, read, reasons_of, tags_of};
    use super::*;
    use crate::comments::classify::NotProseReason;
    use crate::comments::extract::{DOCSTRING, comments_of};
    use crate::document::Segment;

    fn spans_in_code(pattern: &Regex, text: &str, columns: &[Option<usize>]) -> (String, Vec<Option<usize>>) {
        let mut chars: Vec<char> = text.chars().collect();
        for m in pattern.find_iter(text) {
            let c_start = byte_to_char_idx(text, m.start());
            let c_end = byte_to_char_idx(text, m.end());
            if c_end > c_start {
                chars[c_start] = '`';
                chars[c_end - 1] = '`';
            }
        }
        (chars.into_iter().collect(), columns.to_vec())
    }

    #[test]
    fn row_handles_unicode_columns_and_byte_start() -> Result<(), Box<dyn std::error::Error>> {
        let text = "  \u{03b1}\u{03b2} prose";
        let cols: Vec<Option<usize>> = (0..text.chars().count()).map(Some).collect();
        let mut row = Row::new(1, text.to_string(), cols, "///".to_string());
        assert_eq!(row.indent(), 2);
        let byte_start = text.find("prose").ok_or("missing prose offset")?;
        row.decide(Role::Prose, byte_start, true, false);
        let (sliced_text, sliced_cols) = row.apply_start();
        assert_eq!(sliced_text, "prose");
        assert_eq!(sliced_cols, &[Some(5), Some(6), Some(7), Some(8), Some(9)]);

        row.trim_leading_chars(3);
        assert_eq!(row.text, "\u{03b2} prose");
        assert_eq!(row.columns.len(), row.text.chars().count());
        Ok(())
    }

    #[test]
    fn registry_selects_step_one_readers() -> Result<(), Box<dyn std::error::Error>> {
        assert_eq!(DOC_FORMATS.len(), 15);
        let style = DocStyle::default();
        let py = reader_for(Some(Language::Python), DOCSTRING, style, &[], &[]).ok_or("missing python reader")?;
        assert!(py.dedent());
        assert!(!py.own_code());
        assert!(reader_for(Some(Language::Python), "#", style, &[], &[]).is_none());

        for lang in [Language::C, Language::Cpp] {
            for marker in ["///", "//!", "/**", "/*!"] {
                let reader = reader_for(Some(lang), marker, style, &[], &[]).ok_or("missing doxygen reader")?;
                assert!(!reader.dedent());
                assert!(reader.own_code());
            }
            assert!(reader_for(Some(lang), "//", style, &[], &[]).is_none());
        }
        assert!(block_joins(Some(Language::Lua), "---", "--", DocStyle { lua_doc: LuaDocStyle::LuaCats, ..style }));
        assert!(block_joins(Some(Language::Lua), "---", "--", DocStyle { lua_doc: LuaDocStyle::LDoc, ..style }));
        assert!(!block_joins(Some(Language::Cpp), "///", "///", style));
        Ok(())
    }

    #[test]
    fn splice_and_spans_in_code_preserve_unicode_columns() -> Result<(), Box<dyn std::error::Error>> {
        let text = "See \u{03b1} [x] end.";
        let cols: Vec<Option<usize>> = (0..text.chars().count()).map(Some).collect();
        let mut row = Row::new(1, text.to_string(), cols.clone(), "///".to_string());
        let start = text.find("[x]").ok_or("missing [x]")?;
        splice(&mut row, &[(start, start + 3, "`x`".to_string(), vec![Some(6), Some(7), Some(8)])]);
        assert_eq!(row.text, "See \u{03b1} `x` end.");
        assert_eq!(row.columns.len(), row.text.chars().count());

        let re = Regex::new(r"\[[^\]]+\]")?;
        let (coded, kept_cols) = spans_in_code(&re, text, &cols);
        assert_eq!(coded, "See \u{03b1} `x` end.");
        assert_eq!(kept_cols, cols);
        Ok(())
    }

    fn ordered(name: &str, text: &str) -> TestResult<Vec<(String, String)>> {
        let comments = comments_of(name, text).ok_or_else(|| format!("no comments in {name}"))?;
        Ok(comments.into_values().map(|comment| (comment.marker, comment.text)).collect())
    }

    fn pair(marker: &str, text: &str) -> Vec<(String, String)> {
        vec![(marker.to_string(), text.to_string())]
    }

    #[test]
    fn the_registry_finds_the_reader_from_the_language_and_the_marker() {
        let style = DocStyle::default();
        for (language, marker) in [
            (Language::Python, DOCSTRING),
            (Language::JavaScript, "/**"),
            (Language::TypeScript, "/**"),
            (Language::Tsx, "/**"),
            (Language::Rust, "///"),
            (Language::Rust, "//!"),
            (Language::Rust, "/**"),
            (Language::Rust, "/*!"),
            (Language::Dart, "///"),
            (Language::Dart, "/**"),
            (Language::Swift, "///"),
            (Language::Swift, "/**"),
            (Language::CSharp, "///"),
            (Language::CSharp, "/**"),
            (Language::C, "///"),
            (Language::C, "/**"),
            (Language::Cpp, "//!"),
            (Language::Cpp, "/*!"),
            (Language::Java, "/**"),
            (Language::Kotlin, "/**"),
            (Language::Java, "///"),
            (Language::Scala, "/**"),
        ] {
            assert!(reader_for(Some(language), marker, style, &[], &[]).is_some(), "{language:?} {marker}");
        }
        for (language, marker) in [
            (Some(Language::Python), "#"),
            (Some(Language::Python), "/**"),
            (Some(Language::JavaScript), "//"),
            (Some(Language::JavaScript), "/*"),
            (Some(Language::Cpp), "//"),
            (Some(Language::Cpp), "/*"),
            (Some(Language::C), "#"),
            (Some(Language::Java), "//"),
            (Some(Language::Scala), "//"),
            (Some(Language::Scala), "/*"),
            (Some(Language::Kotlin), "//"),
            (Some(Language::Kotlin), "/*"),
            (None, "/**"),
            (Some(Language::Rust), "//"),
            (Some(Language::CSharp), "/*"),
            (Some(Language::Go), "/*"),
            (Some(Language::Go), "///"),
        ] {
            assert!(reader_for(language, marker, style, &[], &[]).is_none(), "{language:?} {marker}");
        }
    }

    #[test]
    fn a_go_comment_is_a_doc_comment_only_before_a_declaration() {
        let style = DocStyle::default();
        let lines: Vec<String> =
            ["// Name does a thing.", "func Name() {}", "", "// A note.", "", "x := 1"].map(String::from).to_vec();
        assert!(reader_for(Some(Language::Go), "//", style, &lines, &[1]).is_some());
        assert!(reader_for(Some(Language::Go), "//", style, &lines, &[4]).is_none());
        assert!(reader_for(Some(Language::Go), "//", style, &[], &[]).is_none());
    }

    #[test]
    fn the_labels_of_the_project_are_tags_in_each_format() -> TestResult {
        let cases = [
            ("a.rs", "/// Does a thing.\n///\n/// Safety: Call it once.\n/// Ref: Other.\nfn f() {}\n"),
            ("a.dart", "/// Does a thing.\n///\n/// Safety: Call it once.\n/// Ref: Other.\nvoid f() {}\n"),
            ("a.swift", "/// Does a thing.\n///\n/// Safety: Call it once.\n/// Ref: Other.\nfunc f() {}\n"),
            ("a.go", "// Name does a thing.\n//\n// Safety: Call it once.\n// Ref: Other.\nfunc Name() {}\n"),
            ("a.cs", "/// <summary>Does a thing.</summary>\n/// Safety: Call it once.\n/// Ref: Other.\nvoid F() {}\n"),
        ];
        let config = tags_of(&["Ref:"], &["Safety:"]);
        for (name, text) in cases {
            let prose = prose_of(name, text, &config)?;
            assert_eq!(prose.last().map(String::as_str), Some("Call it once."), "{name}");
            assert!(!prose.join(" ").contains("Other."), "{name}");
        }
        Ok(())
    }

    #[test]
    fn a_block_comment_keeps_the_indent_beyond_the_indent_of_its_lines() -> TestResult {
        let bare = "/**\n   Does a thing.\n\n       let x = 1;\n\n   The end.\n*/\nX\n";
        let starred = "/**\n * Does a thing.\n *\n *     let x = 1;\n *\n * The end.\n */\nX\n";
        for name in ["a.rs", "a.dart", "a.swift"] {
            for text in [bare, starred] {
                let classified = read(name, text, &Tags::default())?;
                let segments: Vec<String> = classified.segments.iter().map(Segment::text).collect();
                assert_eq!(segments, ["Does a thing.", "The end."], "{name} {text:?}");
                assert!(!classified.not_prose.is_empty(), "{name} {text:?}");
                assert!(classified.not_prose.values().all(|reason| *reason == NotProseReason::Code), "{name} {text:?}");
            }
        }
        Ok(())
    }

    #[test]
    fn a_fence_and_not_an_indent_marks_code_in_a_block_comment_in_c() -> TestResult {
        let config = Tags::default();
        let indented = "/*\n * Does a thing.\n *\n *     x = f();\n */\nint x;\n";
        assert_eq!(reasons_of("a.c", indented, &config)?, BTreeMap::from([(4, NotProseReason::CommentedCode)]));
        let fenced = "/*\n * Does a thing.\n *\n * ```\n * x = f();\n * ```\n */\nint x;\n";
        assert_eq!(
            reasons_of("a.c", fenced, &config)?,
            BTreeMap::from([(4, NotProseReason::Code), (5, NotProseReason::Code), (6, NotProseReason::Code)])
        );
        let plain = "/* Does a thing.\n   It goes on. */\nint x;\n";
        assert_eq!(
            read("a.c", plain, &config)?.segments.iter().map(Segment::text).collect::<Vec<_>>(),
            ["Does a thing.\nIt goes on."]
        );
        Ok(())
    }

    #[test]
    fn a_tag_of_doxygen_is_text_outside_a_doc_comment() -> TestResult {
        let configured = tags_of(&["param", "return", "see"], &[]);
        for (name, text) in [
            ("a.cpp", "// @param x the value\n"),
            ("a.py", "# @param x the value\n"),
            ("a.sh", "# @return the value\n"),
            ("a.go", "// @see Other\n"),
        ] {
            assert_eq!(prose_of(name, text, &Tags::default())?, [text[2..].trim()], "{name}");
            assert!(prose_of(name, text, &configured)?.is_empty(), "{name}");
        }
        Ok(())
    }

    #[test]
    fn the_default_labels_apply_in_every_comment() -> TestResult {
        for (name, text) in [("a.cpp", "// TODO: fix the thing\n"), ("a.py", "# TODO: fix the thing\n")] {
            assert_eq!(prose_of(name, text, &Tags::default())?, ["fix the thing"], "{name}");
        }
        Ok(())
    }

    #[test]
    fn a_line_indented_by_a_tab_is_aligned_text_in_each_kind_of_comment() -> TestResult {
        for (name, marker) in [("a.py", "#"), ("a.c", "//"), ("a.go", "//"), ("a.sh", "#"), ("a.lua", "--")] {
            let text = format!("{marker} Does a thing.\n{marker}\n{marker}\tf(1)\n");
            let classified = read(name, &text, &Tags::default())?;
            assert_eq!(classified.not_prose, BTreeMap::from([(3, NotProseReason::Aligned)]), "{name}");
            assert_eq!(prose_of(name, &text, &Tags::default())?, ["Does a thing."], "{name}");
        }
        Ok(())
    }

    #[test]
    fn a_tab_indent_still_continues_a_list_item_and_a_tag() -> TestResult {
        let item = "// - One item that\n//\tcontinues here.\n// - Another item.\n";
        assert!(reasons_of("a.rs", item, &Tags::default())?.is_empty());
        let tag = "// @contract The contract\n//\tcontinues here.\n";
        let config = tags_of(&[], &["contract"]);
        assert!(reasons_of("a.c", tag, &config)?.is_empty());
        Ok(())
    }

    #[test]
    fn the_split_gives_the_run_as_the_marker_and_no_text() -> TestResult {
        for (name, raw, base) in [
            ("a.py", "##", "#"),
            ("a.py", "###", "#"),
            ("a.lua", "---", "--"),
            ("a.tex", "%%", "%"),
            ("a.tex", "%%%", "%"),
        ] {
            assert_eq!(ordered(name, &format!("{raw}\n"))?, pair(raw, ""), "{raw} {base}");
        }
        assert_eq!(ordered("a.py", "## Text.\n")?, pair("##", "Text."));
        assert_eq!(ordered("a.py", "#\n")?, pair("#", ""));
        assert_eq!(ordered("a.py", "#####\n")?, pair("#", "####"));
        assert_eq!(ordered("a.lua", "--------\n")?, pair("--", "------"));
        Ok(())
    }

    #[test]
    fn the_empty_line_keeps_a_block_of_its_marker_in_one_piece() -> TestResult {
        for (name, text) in [
            ("a.py", "## First.\n##\n## Second.\n"),
            ("a.rb", "## First.\n##\n## Second.\n"),
            ("a.lua", "--- First.\n---\n--- Second.\n"),
            ("a.tex", "%% First.\n%%\n%% Second.\n"),
        ] {
            let classified = read(name, text, &Tags::default())?;
            let segments: Vec<String> = classified.segments.iter().map(Segment::text).collect();
            assert_eq!(segments, ["First.\n\nSecond."], "{name}");
        }
        Ok(())
    }
}
