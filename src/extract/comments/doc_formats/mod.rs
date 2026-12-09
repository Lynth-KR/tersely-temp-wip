// SPDX-License-Identifier: MIT
//! The readers of the doc comment formats live in this module, and so do the row types that they share.

pub(crate) mod clang_comment;
pub(crate) mod cmark;
pub(crate) mod commonmark;
pub(crate) mod csharp;
pub(crate) mod dart;
pub(crate) mod docstring;
pub(crate) mod doxygen;
pub(crate) mod go;
pub(crate) mod html;
pub(crate) mod inline;
pub(crate) mod javadoc;
pub(crate) mod jsdoc;
pub(crate) mod kdoc;
pub(crate) mod ldoc;
pub(crate) mod luacats;
pub(crate) mod rust;
pub(crate) mod scaladoc;
pub(crate) mod swift;
pub(crate) mod typedoc;
pub(crate) mod yard;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::extract::comments::extract::{Comment, Language};
use crate::extract::text::Tags;

use csharp::CSharpDoc;
use dart::DartDoc;
use docstring::Docstring;
use doxygen::Doxygen;
use go::GoDoc;
use javadoc::{Javadoc, JavadocMarkdown};
use jsdoc::JsDoc;
use kdoc::KDoc;
use ldoc::LDoc;
use luacats::LuaCats;
use rust::RustDoc;
use scaladoc::{Scaladoc, ScaladocWiki};
use swift::SwiftDoc;
use typedoc::TypeDoc;
use yard::Yard;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum DocstringStyle {
    #[default]
    Google,
    Numpy,
    Sphinx,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum LuaDocStyle {
    #[default]
    LuaCats,
    /// LDoc with the default format `plain`.
    LDoc,
    /// LDoc with `format = 'markdown'` in its `config.ld`, which `markdown.lua` renders.
    #[serde(rename = "ldoc-markdown")]
    LDocMarkdown,
    /// LDoc with `format = 'commonmark'` in its `config.ld`, which a CommonMark library renders.
    #[serde(rename = "ldoc-commonmark")]
    LDocCommonmark,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum ScaladocStyle {
    #[default]
    Markdown,
    Wiki,
}

/// This enum names the style of the JSDoc comments of JavaScript.
/// JSDoc 4 reads a description as HTML, and as Markdown when its `markdown` plugin is on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum JsDocStyle {
    #[default]
    #[serde(rename = "jsdoc")]
    JsDoc,
    #[serde(rename = "jsdoc-markdown")]
    JsDocMarkdown,
}

/// This enum names the style of the Ruby doc comments.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum RubyDocStyle {
    /// YARD 0.9.46 with its own provider `HybridMarkdown`, which reads `--markup rdoc` and `--markup markdown`.
    #[default]
    #[serde(rename = "yard")]
    Yard,
    /// YARD with the `rdoc` library as the provider: `--markup-provider rdoc`, or YARD before 0.9.40.
    #[serde(rename = "yard-rdoc")]
    YardRdoc,
    /// YARD with a CommonMark provider such as `commonmarker`, which `--markup-provider` names.
    #[serde(rename = "yard-markdown")]
    YardMarkdown,
}

/// This struct passes the selections of the doc comment dialects to the format readers.
/// It keeps the readers free of the full `Config`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct DocStyle {
    pub(crate) docstring: DocstringStyle,
    pub(crate) lua_doc: LuaDocStyle,
    pub(crate) scaladoc: ScaladocStyle,
    pub(crate) js_doc: JsDocStyle,
    pub(crate) ruby_doc: RubyDocStyle,
}

/// An `Edited` value holds a line and its columns after an edit, with one place for each byte of the line.
pub(crate) type Edited = (String, Vec<Option<u32>>);

/// This enum gives the role of one doc comment line after format classification.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Role {
    Prose,
    Markup,
    Code,
}

/// A row is one line of a doc comment without the indent of the comment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Row {
    pub(crate) number: usize,
    pub(crate) text: String,
    /// `columns` holds the source place of each byte of `text`, so `columns.len() == text.len()`.
    /// Every byte of a character holds the place of that character.
    pub(crate) columns: Vec<Option<u32>>,
    /// This flag is true when the comment marker of the row is `---`, which LuaCATS reads and LDoc does not.
    pub(crate) triple_dash: bool,
    pub(crate) role: Option<Role>,
    /// This is the UTF-8 byte index in `text` where prose starts when the line opens with markup.
    pub(crate) start: usize,
    pub(crate) begin: bool,
    pub(crate) tagged: bool,
}

impl Row {
    /// Creates a row with default unset role and flags.
    pub(crate) fn new(number: usize, text: String, columns: Vec<Option<u32>>, marker: &str) -> Self {
        Self { number, text, columns, triple_dash: marker == "---", role: None, start: 0, begin: false, tagged: false }
    }

    /// Reports whether the line holds only whitespace.
    pub(crate) fn blank(&self) -> bool {
        self.text.trim().is_empty()
    }

    /// Returns the byte length of the whitespace that leads `text`.
    pub(crate) fn indent(&self) -> usize {
        self.text.len() - self.text.trim_start().len()
    }

    fn decide(&mut self, role: Role, start: usize, begin: bool, tagged: bool) {
        self.role = Some(role);
        self.start = start;
        self.begin = begin;
        self.tagged = tagged;
    }

    /// Decides the row as markup outside any tag.
    pub(crate) fn markup(&mut self) {
        self.decide(Role::Markup, 0, false, false);
    }

    /// Decides the row as the markup of a tag.
    pub(crate) fn tag_markup(&mut self) {
        self.decide(Role::Markup, 0, false, true);
    }

    /// Decides the row as code outside any tag.
    pub(crate) fn code(&mut self) {
        self.decide(Role::Code, 0, false, false);
    }

    /// Decides the row as code on the line of a tag.
    pub(crate) fn tag_code(&mut self) {
        self.decide(Role::Code, 0, false, true);
    }

    /// Decides the row as prose outside any tag.
    pub(crate) fn prose(&mut self) {
        self.decide(Role::Prose, 0, false, false);
    }

    /// Decides the row as prose from byte `start`, continuing the prose before it.
    pub(crate) fn prose_at(&mut self, start: usize) {
        self.decide(Role::Prose, start, false, false);
    }

    /// Decides the row as prose that starts a segment at byte `start`, after the head of a tag when `tagged`.
    pub(crate) fn prose_from(&mut self, start: usize, tagged: bool) {
        self.decide(Role::Prose, start, true, tagged);
    }

    /// Decides the row as prose that continues the text of a tag.
    pub(crate) fn tag_continuation(&mut self) {
        self.decide(Role::Prose, 0, false, true);
    }

    /// Decides the row as `role` outside any tag.
    pub(crate) fn untagged(&mut self, role: Role) {
        self.decide(role, 0, false, false);
    }

    /// Decides the head of a tag that ends at byte `end`.
    /// The row is markup when the rest of it is blank, and prose from `end` otherwise.
    pub(crate) fn head_at(&mut self, end: usize) {
        if self.text[end..].trim().is_empty() {
            self.tag_markup();
        } else {
            self.prose_from(end, true);
        }
    }

    /// Makes the row start a segment of a tag, and leaves its role open.
    pub(crate) fn begin_tagged(&mut self) {
        self.begin = true;
        self.tagged = true;
    }

    /// Slices `text` and `columns` from `self.start`.
    pub(crate) fn apply_start(&self) -> (&str, &[Option<u32>]) {
        let start = self.start.min(self.text.len());
        (&self.text[start..], &self.columns[start..])
    }

    /// Drops the first `count` bytes from `text` and `columns`, or fewer when `count` lies inside a character.
    pub(crate) fn trim_leading(&mut self, count: usize) {
        let count = self.text.floor_char_boundary(count);
        self.text.drain(..count);
        self.columns.drain(..count);
    }
}

/// Every doc comment format in `DOC_FORMATS` implements this contract.
pub(crate) trait DocFormat: Sync {
    fn languages(&self) -> &'static [Language];

    /// Returns the name of this format, which is the name of its type.
    fn name(&self) -> &'static str {
        let path = std::any::type_name::<Self>();
        path.rsplit("::").next().unwrap_or(path)
    }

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

    /// Reports whether this is the default format of the comments that no reader claims.
    /// Such a comment keeps its blank rows in its segment, and starts a tag state only at the margin.
    fn is_plain(&self) -> bool {
        false
    }

    /// Reports whether a line with `marker` joins a block that opened with `first`.
    fn joins(&self, _first: &str, _marker: &str, _style: DocStyle) -> bool {
        false
    }

    /// Returns the text and the columns of each row of `block` from the source `lines`, or `None` to keep the text of
    /// extraction.
    /// A format overrides it when its doc tool reads the text of a comment from the source in another way.
    fn source_text(
        &self,
        _lines: &[String],
        _comments: &BTreeMap<usize, Comment>,
        _block: &[usize],
    ) -> Option<Vec<Edited>> {
        None
    }

    /// Classifies each row of one doc comment block using `tags` and `style`.
    fn read(&self, rows: &mut [Row], tags: &Tags, style: DocStyle);

    /// Removes inline markup from the prose in `text` and keeps `columns` aligned with it.
    /// It returns `None` when the line needs no change.
    fn clean(&self, _text: &str, _columns: &[Option<u32>]) -> Option<Edited> {
        None
    }
}

/// This registry lists all built-in doc comment format readers in order.
pub(crate) static DOC_FORMATS: &[&dyn DocFormat] = &[
    &Docstring,
    &JsDoc,
    &TypeDoc,
    &Doxygen,
    &Javadoc,
    &JavadocMarkdown,
    &KDoc,
    &Scaladoc,
    &ScaladocWiki,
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

/// Finds where the head of a tag ends and returns the index of that row and the byte offset in it.
/// The text of the tag is `rows[index]` after `tag_end` and the rows up to `end`, joined by newlines.
/// `find` returns the byte offset in that text where the head ends.
pub(crate) fn head_place(
    rows: &[Row],
    index: usize,
    end: usize,
    tag_end: usize,
    find: impl FnOnce(&str) -> Option<usize>,
) -> Option<(usize, usize)> {
    let texts: Vec<&str> = std::iter::once(&rows[index].text[tag_end..])
        .chain(rows[index + 1..end].iter().map(|row| row.text.as_str()))
        .collect();
    let (line, column) = locate(&texts, find(&texts.join("\n"))?);
    Some((index + line, if line == 0 { column + tag_end } else { column }))
}

/// Decides lines after the head of a tag as the prose that continues it.
pub(crate) fn mark_continuation(rows: &mut [Row]) {
    for row in rows.iter_mut().filter(|row| row.role.is_none() && !row.blank()) {
        row.tag_continuation();
    }
}

/// These helpers read a source text through the whole comment pipeline for the tests of the readers.
#[cfg(test)]
pub(crate) mod testing {
    use std::collections::{BTreeMap, BTreeSet};

    use crate::extract::comments::classify::{Classified, NotProseReason, classify, mark_code, own_code_lines};
    use crate::extract::comments::doc_formats::{DocStyle, Edited};
    use crate::extract::comments::extract::{comments_of, language_of};
    use crate::extract::text::Tags;

    pub(crate) type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

    /// Returns the result of `clean`, or the unchanged line when `clean` returns `None`.
    pub(crate) fn applied(
        clean: impl FnOnce(&str, &[Option<u32>]) -> Option<Edited>,
        text: &str,
        columns: &[Option<u32>],
    ) -> Edited {
        clean(text, columns).unwrap_or_else(|| (text.to_string(), columns.to_vec()))
    }

    /// Returns the tags of a project from its line tags and its paragraph tags.
    pub(crate) fn tags_of(line: &[&str], paragraph: &[&str]) -> Tags {
        Tags::new(line.iter().copied(), paragraph.iter().copied())
    }

    /// Classifies the comments of `text` as the file `name` under `tags`.
    pub(crate) fn read(name: &str, text: &str, tags: &Tags) -> TestResult<Classified> {
        let mut comments = comments_of(name, text).ok_or_else(|| format!("no comments in {name}"))?;
        let lines: Vec<String> = text.lines().map(str::to_string).collect();
        let language = language_of(name);
        let style = DocStyle::default();
        let own = own_code_lines(&lines, &comments, language, style);
        mark_code(&mut comments, &own);
        Ok(classify(&lines, &comments, &BTreeSet::new(), tags, language, style))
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

    use std::collections::BTreeMap;

    use super::testing::{TestResult, prose_of, read, reasons_of, tags_of};
    use super::*;
    use crate::extract::comments::classify::NotProseReason;
    use crate::extract::comments::extract::{DOCSTRING, comments_of};
    use crate::extract::document::Segment;
    use crate::extract::document::{narrow, places_of};

    #[test]
    fn row_handles_unicode_columns_and_byte_start() -> Result<(), Box<dyn std::error::Error>> {
        let text = "  \u{03b1}\u{03b2} prose";
        let cols = places_of(text, 0);
        let mut row = Row::new(1, text.to_string(), cols, "///");
        assert_eq!(row.indent(), 2);
        let byte_start = text.find("prose").ok_or("missing prose offset")?;
        row.prose_from(byte_start, false);
        let (sliced_text, sliced_cols) = row.apply_start();
        assert_eq!(sliced_text, "prose");
        assert_eq!(sliced_cols, &[Some(7), Some(8), Some(9), Some(10), Some(11)]);

        row.trim_leading(3);
        assert_eq!(row.text, "\u{03b1}\u{03b2} prose");
        row.trim_leading(2);
        assert_eq!(row.text, "\u{03b2} prose");
        assert_eq!(row.columns, places_of("\u{03b2} prose", 4));
        Ok(())
    }

    #[test]
    fn registry_selects_step_one_readers() -> Result<(), Box<dyn std::error::Error>> {
        assert_eq!(DOC_FORMATS.len(), 17);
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
    fn edit_preserves_unicode_columns() -> Result<(), Box<dyn std::error::Error>> {
        let text = "See \u{03b1} [x] end.";
        let cols = places_of(text, 0);
        let start = text.find("[x]").ok_or("missing [x]")?;
        let mut edit = inline::Edit::new(text, &cols);
        edit.keep(start);
        edit.put("`x`", None);
        edit.drop(start + 3);
        let (edited, edited_cols) = edit.done().unwrap_or_default();
        assert_eq!(edited, "See \u{03b1} `x` end.");
        assert_eq!(edited_cols.len(), edited.len());
        assert_eq!(edited_cols[4..10], [Some(4), Some(4), Some(6), None, None, None]);
        Ok(())
    }

    /// Asserts that `columns` holds one place for each byte of `text` and the same place for each byte of a character.
    fn assert_per_byte(text: &str, columns: &[Option<u32>]) {
        assert_eq!(columns.len(), text.len(), "{text:?}");
        for (at, ch) in text.char_indices() {
            let bytes = &columns[at..at + ch.len_utf8()];
            assert!(bytes.iter().all(|place| *place == bytes[0]), "{ch:?} of {text:?}: {bytes:?}");
        }
    }

    #[test]
    fn columns_hold_one_place_for_each_byte_after_each_kind_of_edit() {
        let text = "\u{e9}\u{20ac}\u{1f600} [x] end";
        let cols = places_of(text, 0);
        assert_per_byte(text, &cols);
        let emoji = text.find('\u{1f600}').unwrap_or_default();
        let after_emoji = emoji + '\u{1f600}'.len_utf8();

        let mut edit = inline::Edit::new(text, &cols);
        edit.keep(after_emoji);
        assert_eq!(edit.done(), None);

        let mut edit = inline::Edit::new(text, &cols);
        edit.keep("\u{e9}".len());
        edit.drop(after_emoji);
        let (dropped, dropped_cols) = edit.done().unwrap_or_default();
        assert_per_byte(&dropped, &dropped_cols);
        assert_eq!(dropped, "\u{e9} [x] end");
        assert_eq!(dropped_cols[2], Some(9));

        let mut edit = inline::Edit::new(text, &cols);
        edit.keep(emoji);
        edit.put("\u{20ac}\u{1f600}", Some(7));
        edit.drop(after_emoji);
        let (put, put_cols) = edit.done().unwrap_or_default();
        assert_per_byte(&put, &put_cols);
        assert_eq!(put_cols[emoji..emoji + 7], [Some(7); 7]);

        let mut edit = inline::Edit::new(text, &cols);
        edit.swap(emoji, "`");
        let (swapped, swapped_cols) = edit.done().unwrap_or_default();
        assert_per_byte(&swapped, &swapped_cols);
        assert_eq!(swapped_cols[emoji], Some(narrow(emoji)));
        assert_eq!(swapped_cols[emoji + 1], Some(narrow(after_emoji)));

        let start = text.find("[x]").unwrap_or_default();
        let mut edit = inline::Edit::new(text, &cols);
        edit.keep(start);
        edit.code(start + 1, start + 2, start + 3);
        let (coded, coded_cols) = edit.done().unwrap_or_default();
        assert_per_byte(&coded, &coded_cols);
        assert_eq!(coded, "\u{e9}\u{20ac}\u{1f600} `x` end");

        let mut row = Row::new(1, format!("  {text}"), places_of(&format!("  {text}"), 0), "///");
        row.trim_leading(row.indent());
        assert_eq!(row.text, text);
        assert_per_byte(&row.text, &row.columns);
        row.trim_leading("\u{e9}\u{20ac}".len());
        assert_per_byte(&row.text, &row.columns);
        assert_eq!(row.columns[0], Some(narrow(2 + emoji)));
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
