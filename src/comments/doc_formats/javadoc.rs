// SPDX-License-Identifier: MIT
//! This module reads Javadoc comments (`/** */`) and Java Markdown comments (`///`, JEP 467).

use std::collections::BTreeMap;
use std::sync::LazyLock;

use fancy_regex::{Captures as FancyCaptures, Regex as FancyRegex};
use regex::Regex;

mod parser;
mod reference;

use crate::comments::doc_formats::cmark::{Tool, body_roles};
use crate::comments::doc_formats::commonmark::{indent_of, unindent};
use crate::comments::doc_formats::inline::{
    Closer, Edit, Line, Scanner, close_brace, decide_tag, in_span, outside_spans, outside_spans_plain, scan_row,
    skip_spaces,
};
use crate::comments::doc_formats::{DocFormat, DocStyle, Edited, Role, Row};
use crate::comments::extract::{Comment, Language};
use crate::document::places_of;
use crate::text::{DocTag, Tags, match_tag};

const TAG_OF_HTML: &str = concat!(
    r"</?(?:a|abbr|b|big|blockquote|br|caption|center|cite|code|dd|del|dfn|div|dl|dt|em|font|",
    r"h1|h2|h3|h4|h5|h6|hr|i|img|ins|kbd|li|ol|p|pre|q|s|samp|small|span|strike|strong|sub|",
    r"sup|table|tbody|td|tfoot|th|thead|tr|tt|u|ul|var)\b[^<>]*>",
);

fn prose_tag_words(name: &str) -> Option<usize> {
    match name {
        "param" | "throws" | "exception" | "provides" | "uses" => Some(1),
        "serialField" => Some(2),
        "return" | "deprecated" | "apiNote" | "implSpec" | "implNote" | "serialData" | "serial" => Some(0),
        _ => None,
    }
}

static OPENER_RE: LazyLock<FancyRegex> =
    LazyLock::new(|| crate::compile_fancy_regex(r"(?i:(?P<pre><pre\b[^>]*>)|\{@(?:code|literal|snippet)(?![A-Za-z]))"));

/// Returns the closing `</pre>` pattern shared with Scaladoc.
pub(crate) static END_PRE_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"(?i:</pre\s*>)"));

static HTML_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(&format!(r"(?i:{TAG_OF_HTML})")));

static ONLY_HTML_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::compile_regex(&format!(r"\A(?i:(?:{TAG_OF_HTML}\s*)+)\z")));

static INLINE_CODE_RE: LazyLock<FancyRegex> =
    LazyLock::new(|| crate::compile_fancy_regex(r"(?i:<(code|tt)>([^<`]*)</\1>)"));

static NAME_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"\A[A-Za-z]+"));

static LINK_RE: LazyLock<FancyRegex> = LazyLock::new(|| {
    let identifier = r"[A-Za-z_$][\w$]*";
    let qualified = format!(r"{identifier}(?:\.{identifier})*");
    let member = format!(r"(?:#{identifier}(?:\((?:[^()\[\]\\]|\\[\[\]])*\))?)");
    let reference = format!(r"(?:{qualified}/(?:{qualified}{member}?|{member})?|{qualified}{member}?|{member})");
    let pattern = format!(r"(?<!\\)\[(?P<text>[^\[\]]+)\]\[{reference}\]|(?<!\\)\[(?P<name>{reference})\](?![(\[:])");
    crate::compile_fancy_regex(&pattern)
});

/// Reports whether trimmed `text` holds only HTML tags and whitespace.
pub(crate) fn is_only_html(text: &str) -> bool {
    ONLY_HTML_RE.is_match(text.trim())
}

fn closer_of(found: &FancyCaptures<'_, str>) -> Closer {
    if found.name("pre").is_some() { Closer::Plain(&END_PRE_RE) } else { Closer::Braces { depth: 1 } }
}

/// This is the elements that javadoc shows as a table: a row that opens with one is markup (`docs/configuration.md`).
const TABLE_ELEMENTS: &[&str] = &["table", "caption", "thead", "tbody", "tfoot", "tr", "td", "th"];

/// Classifies each row of a `/** */` Javadoc comment as prose, markup, or code.
///
/// `parser::parse` reads the comment as javac does (`DocCommentParser.parse`), and the rows take their role from the
/// characters that the parse marks.
fn read_javadoc(rows: &mut [Row], tags: &Tags) {
    let mut joined = String::new();
    let mut starts = Vec::with_capacity(rows.len());
    let mut chars = 0usize;
    for (index, row) in rows.iter().enumerate() {
        starts.push(chars);
        joined.push_str(&row.text);
        chars += row.text.chars().count();
        if index + 1 < rows.len() {
            joined.push('\n');
            chars += 1;
        }
    }
    let (_, parsed) = parser::parse(&joined);
    for (row, start) in rows.iter_mut().zip(starts) {
        if row.role.is_some() || row.blank() {
            continue;
        }
        read_row(row, start, &parsed, tags);
    }
}

/// This struct holds the marks of the parse for the characters of one row.
struct RowMarks<'a> {
    parsed: &'a parser::Parsed,
    /// This is the index of the first character of the row in the comment.
    first: usize,
    /// This is the mark of each character, where a character that no node covers is text.
    kinds: Vec<parser::Kind>,
    /// This flag is true for each character of whitespace.
    blank: Vec<bool>,
}

impl RowMarks<'_> {
    /// Reports whether a character that is not whitespace has the kind `kind`.
    fn has(&self, test: impl Fn(parser::Kind, usize) -> bool) -> bool {
        self.kinds.iter().enumerate().any(|(at, &kind)| !self.blank[at] && test(kind, self.first + at))
    }

    /// Returns the element that starts the row at the character `front`, unless it lies inside `<pre>`.
    fn front_element(&self, front: usize) -> Option<&parser::Element> {
        self.parsed.elements.iter().find(|element| element.start == self.first + front && !element.in_pre)
    }

    /// Reports whether the row opens with a table element, which the readers do not read as prose.
    fn is_table(&self, front: usize) -> bool {
        self.front_element(front).is_some_and(|element| TABLE_ELEMENTS.contains(&element.name.as_str()))
    }

    /// Returns the level of the heading that fills the row, from `<h1>` to `<h6>`.
    fn heading_level(&self, front: usize) -> Option<usize> {
        let element = self.front_element(front)?;
        let level = element.name.strip_prefix('h')?.parse::<usize>().ok().filter(|level| (1..=6).contains(level))?;
        let last = self.blank.iter().rposition(|&space| !space).unwrap_or(front);
        let closed = self
            .parsed
            .elements
            .iter()
            .any(|close| close.closing && close.name == element.name && close.end == self.first + last + 1);
        (!element.closing && closed).then_some(level)
    }

    /// Marks the text between `<code>` and `</code>`, and between `<tt>` and `</tt>`, as code.
    fn mark_code_elements(&mut self, text: &str) {
        let opens = self
            .parsed
            .elements
            .iter()
            .filter(|element| !element.closing && matches!(element.name.as_str(), "code" | "tt"));
        for open in opens {
            let close = self
                .parsed
                .elements
                .iter()
                .find(|close| close.closing && close.name == open.name && close.start >= open.end);
            let Some((from, to)) =
                close.and_then(|close| open.end.checked_sub(self.first).zip(close.start.checked_sub(self.first)))
            else {
                continue;
            };
            if from < to
                && to <= self.kinds.len()
                && self.kinds[from..to].iter().all(|&kind| kind == parser::Kind::Prose)
                && !text.chars().skip(from).take(to - from).any(|ch| ch == '`')
            {
                self.kinds[from..to].fill(parser::Kind::Code);
            }
        }
    }

    /// Returns the length and the text of the entity or the escape that starts at the character `at` of the row.
    /// It gives the text that the doclet shows, and only for a character of text.
    fn shown_at(&self, at: usize) -> Option<(usize, &str)> {
        let (length, text) = self.parsed.shown[self.first + at].as_ref()?;
        (self.kinds[at] == parser::Kind::Prose).then_some((*length, text.as_str()))
    }

    /// Reports whether the character `at` of the row is a later character of an entity or an escape.
    fn inside_shown(&self, at: usize) -> bool {
        (1..=at.min(8)).any(|back| self.shown_at(at - back).is_some_and(|(length, _)| back < length))
    }

    /// Returns what the doclet does with each character, and the texts that it shows for the entities and the escapes.
    fn acts(&self) -> (Vec<Act>, Vec<String>) {
        let mut texts = Vec::new();
        let acts = self
            .kinds
            .iter()
            .enumerate()
            .map(|(at, kind)| match kind {
                parser::Kind::Prose | parser::Kind::Unset => match self.shown_at(at) {
                    Some((_, text)) => {
                        texts.push(text.to_string());
                        Act::Show(texts.len() - 1)
                    }
                    None if self.inside_shown(at) => Act::Drop,
                    None => Act::Keep,
                },
                parser::Kind::Code if self.parsed.hidden[self.first + at] => Act::Drop,
                parser::Kind::Code => Act::Code,
                parser::Kind::Markup | parser::Kind::Head => Act::Drop,
            })
            .collect();
        (acts, texts)
    }
}

/// Decides one row of a `/** */` comment from the marks of the parse of its characters, which begin at `first`.
fn read_row(row: &mut Row, first: usize, parsed: &parser::Parsed, tags: &Tags) {
    let lead = row.indent();
    let first = first + row.text[..lead].chars().count();
    row.trim_leading(lead);
    let kinds = (0..row.text.chars().count())
        .map(|at| match parsed.kinds[first + at] {
            parser::Kind::Unset => parser::Kind::Prose,
            kind => kind,
        })
        .collect();
    let blank: Vec<bool> = row.text.chars().map(parser::is_whitespace).collect();
    let Some(front) = blank.iter().position(|&space| !space) else {
        return;
    };
    let mut marks = RowMarks { parsed, first, kinds, blank };
    let tag_row = parsed.tags.iter().any(|tag| tag.at == first + front);
    if tag_row
        && let Some(DocTag { sigil: '@', name, .. }) = match_tag(&row.text)
        && tags.contains(name)
    {
        // A tag of the project owns the row, and the classifier reads it.
        return;
    }
    // The text of a table is no prose (`docs/configuration.md`).
    if marks.is_table(front) {
        if tag_row {
            row.tag_markup();
        } else {
            row.markup();
        }
        return;
    }
    // `<code>` and `<tt>` hold code (`docs/configuration.md`).
    marks.mark_code_elements(&row.text);
    let prose = marks.has(|kind, _| kind == parser::Kind::Prose);
    let code = marks.has(|kind, at| kind == parser::Kind::Code && !parsed.block[at] && !parsed.hidden[at]);
    if !prose && !code {
        // Only the code of a block is code, and a line of inline code stays in the paragraph.
        let block = marks.has(|kind, at| kind == parser::Kind::Code && parsed.block[at]);
        match (block, tag_row) {
            (true, true) => row.tag_code(),
            (true, false) => row.code(),
            (false, true) => row.tag_markup(),
            (false, false) => row.markup(),
        }
        return;
    }
    // The text that opens with the markup of a block starts after it.
    let cut = marks
        .kinds
        .iter()
        .zip(&marks.blank)
        .position(|(&kind, &space)| !space && kind != parser::Kind::Head)
        .unwrap_or(marks.kinds.len());
    // A heading is a Markdown heading for the rules, as for the headings of Doxygen, Go and Scaladoc (ADR 22).
    let heading = marks.heading_level(front);
    edit_row(row, cut, &marks.acts(), heading);
    if heading.is_some() {
        row.prose();
    } else if cut > 0 {
        let start = row.text.char_indices().nth(cut).map_or(row.text.len(), |(at, _)| at);
        row.prose_from(start, tag_row);
    } else {
        let lead = row.indent();
        row.trim_leading(lead);
    }
}

/// This enum is what the doclet does with a character of a row that has prose.
#[derive(PartialEq, Clone, Copy)]
enum Act {
    Keep,
    Drop,
    Code,
    /// This is the first character of an entity or an escape, which gives the text that the doclet shows.
    Show(usize),
}

/// Applies `acts` to the characters of `row` from the character `cut`, and keeps the columns.
/// The text of a heading gets the `#` of a Markdown heading, and the text before `cut` goes.
fn edit_row(row: &mut Row, cut: usize, (acts, texts): &(Vec<Act>, Vec<String>), heading: Option<usize>) {
    let bytes: Vec<usize> = row.text.char_indices().map(|(at, _)| at).chain([row.text.len()]).collect();
    let mut edit = Edit::new(&row.text, &row.columns);
    if let Some(level) = heading {
        edit.put(&format!("{} ", "#".repeat(level)), None);
        edit.drop(bytes[cut]);
    } else {
        edit.keep(bytes[cut]);
    }
    let mut at = cut;
    while at < acts.len() {
        let mut end = at + 1;
        while end < acts.len() && acts[end] == acts[at] && !matches!(acts[at], Act::Show(_)) {
            end += 1;
        }
        match acts[at] {
            Act::Show(index) => {
                edit.keep(bytes[at]);
                edit.put(&texts[index], row.columns[bytes[at]]);
                edit.drop(bytes[end]);
            }
            Act::Keep => edit.keep(bytes[end]),
            Act::Drop => edit.drop(bytes[end]),
            Act::Code => {
                edit.keep(bytes[at]);
                edit.code(bytes[at], bytes[end], bytes[end]);
            }
        }
        at = end;
    }
    edit.keep(row.text.len());
    if let Some((text, columns)) = edit.done() {
        row.text = text;
        row.columns = columns;
    }
}

/// Classifies each row of a `///` Java Markdown comment as prose, markup, or code.
fn read_markdown_javadoc(rows: &mut [Row], tags: &Tags) {
    unindent(rows);
    let roles = body_roles(rows, Tool::JavadocMarkdown);
    let mut scanner = Scanner::new(&OPENER_RE, |found| Some(closer_of(found)));
    for (row, role) in rows.iter_mut().zip(roles) {
        if row.role.is_some() {
            continue;
        }
        if (row.blank() || !scanner.is_open())
            && let Some(kind) = role
        {
            row.role = Some(kind);
            continue;
        }
        if row.blank() {
            continue;
        }
        if scan_row(&mut scanner, row) {
            continue;
        }
        if let Some(DocTag { sigil, name, end }) = match_tag(&row.text)
            && sigil == '@'
        {
            if let TagRow::Head(words) = tag_row(&row.text, name, end, tags) {
                decide_tag(row, end, words);
            }
        } else if is_only_html(&row.text) {
            row.markup();
        } else if indent_of(&row.text) > 0 {
            row.role = Some(Role::Prose);
        }
    }
}

/// This enum says what a row that opens with a Javadoc tag asks of the reader.
enum TagRow {
    /// A tag of the project owns the row.
    Project,
    /// The row has the head of `decide_tag` with these words, where `None` makes the row markup.
    Head(Option<usize>),
}

fn tag_row(text: &str, name: &str, end: usize, tags: &Tags) -> TagRow {
    if tags.contains(name) {
        TagRow::Project
    } else if name == "serial" && matches!(text[end..].trim(), "include" | "exclude") {
        TagRow::Head(None)
    } else {
        TagRow::Head(prose_tag_words(name))
    }
}

fn reference_end(text: &str, start: usize, end: usize) -> usize {
    let mut depth: isize = 0;
    for (rel, ch) in text[start..end].char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ if ch.is_whitespace() && depth <= 0 => return start + rel,
            _ => {}
        }
    }
    end
}

/// Removes inline Javadoc tags and HTML markup from `line`, so that Scaladoc and Java Markdown add their own passes.
pub(crate) fn clean_javadoc_line(line: &mut Line<'_>) {
    line.pass(|text, columns, spans| {
        if !text.contains("{@") {
            return None;
        }
        let mut edit = Edit::new(text, columns);
        walk_inline_tags(text, spans, &mut edit, 0, text.len());
        edit.done()
    });
    line.pass(|text, columns, spans| {
        let found = outside_spans(text, spans, &INLINE_CODE_RE);
        if found.is_empty() {
            return None;
        }
        let mut edit = Edit::new(text, columns);
        for caps in found {
            let (Some(m), Some(inner)) = (caps.get(0), caps.get(2)) else {
                continue;
            };
            edit.keep(m.start());
            edit.code(inner.start(), inner.end(), m.end());
        }
        edit.done()
    });
    line.pass(|text, columns, spans| {
        let found = outside_spans_plain(text, spans, &HTML_RE);
        if found.is_empty() {
            return None;
        }
        let mut edit = Edit::new(text, columns);
        for caps in found {
            let Some(m) = caps.get(0) else {
                continue;
            };
            edit.keep(m.start());
            edit.drop(m.end());
        }
        edit.done()
    });
}

/// Removes inline Javadoc tags, HTML markup, and Markdown reference link brackets from prose.
fn clean_markdown_javadoc(text: &str, columns: &[Option<u32>]) -> Option<Edited> {
    let mut line = Line::new(text, columns);
    clean_javadoc_line(&mut line);
    line.pass(|text, columns, spans| {
        let found = outside_spans(text, spans, &LINK_RE);
        if found.is_empty() {
            return None;
        }
        let mut edit = Edit::new(text, columns);
        for caps in found {
            let Some(m) = caps.get(0) else {
                continue;
            };
            edit.keep(m.start());
            if let Some(name) = caps.name("name")
                && !name.as_str().is_empty()
            {
                edit.code(name.start(), name.end(), m.end());
            } else if let Some(label) = caps.name("text") {
                edit.drop(label.start());
                edit.keep(label.end());
                edit.drop(m.end());
            }
        }
        edit.done()
    });
    line.into_edited()
}

fn walk_inline_tags(text: &str, spans: &[(usize, usize)], edit: &mut Edit<'_>, start: usize, end: usize) {
    let mut at = start;
    while let Some(rel) = text[at..end].find("{@") {
        let open_at = at + rel;
        let Some(name_match) = NAME_RE.find(&text[open_at + 2..]) else {
            at = open_at + 2;
            continue;
        };
        if in_span(spans, open_at) {
            at = open_at + 2;
            continue;
        }
        let name_end = open_at + 2 + name_match.end();
        let (body_end, until) = match close_brace(text, open_at + 1, &mut 1) {
            Some(close) if close < end => (close, close + 1),
            _ => (end, end),
        };
        let body = skip_spaces(text, name_end).min(body_end);
        let kind = name_match.as_str();
        edit.keep(open_at);
        match kind {
            "inheritDoc" | "docRoot" => {
                edit.drop(until);
            }
            "link" | "linkplain" => {
                let target_end = reference_end(text, body, body_end);
                let label = skip_spaces(text, target_end).min(body_end);
                if label < body_end {
                    edit.drop(label);
                    walk_inline_tags(text, spans, edit, label, body_end);
                    edit.drop(until);
                } else {
                    edit.code(body, target_end, until);
                }
            }
            "value" | "systemProperty" => {
                edit.code(body, body_end, until);
            }
            "index" => {
                let term_end = if text[body..body_end].starts_with('"') {
                    text[body + 1..body_end].find('"').map_or(body_end, |q| body + 1 + q + 1)
                } else {
                    reference_end(text, body, body_end)
                };
                edit.drop(body);
                edit.keep(term_end);
                edit.drop(until);
            }
            _ => {
                edit.drop(body);
                walk_inline_tags(text, spans, edit, body, body_end);
                edit.drop(until);
            }
        }
        at = until;
    }
    edit.keep(end);
}

/// Returns the byte range of the text of a comment line, as `JavaTokenizer` cuts it.
/// `from` is the byte at which the reader of the line starts.
/// `trimEndOfComment` removes the stars before the closing slash.
/// Then `trimJavadocComment` removes the indent and all the leading stars.
fn trim_line(line: &str, from: usize) -> (usize, usize) {
    let bytes = line.as_bytes();
    // `trimEndOfComment` skips a run of stars, and the line ends before the run when a slash follows it.
    let mut end = line.len();
    let mut start = from;
    let mut all_blank = true;
    let mut at = from;
    while at < bytes.len() {
        let run = at;
        while at < bytes.len() && bytes[at] == b'*' {
            at += 1;
        }
        if at > run && bytes.get(at) == Some(&b'/') {
            end = run;
            if all_blank {
                start = run;
            }
            break;
        }
        match line[at..].chars().next() {
            Some(ch) => {
                all_blank = all_blank && parser::is_whitespace(ch);
                at += ch.len_utf8();
            }
            None => break,
        }
    }
    // `trimJavadocComment` skips the indent and the stars, and it keeps the indent when no star follows it.
    let text = &line[start.min(end)..end];
    let indent = text.len() - text.trim_start_matches(parser::is_whitespace).len();
    if indent == text.len() {
        return (end, end);
    }
    let rest = &text[indent..];
    let skipped = rest.len() - rest.trim_start_matches('*').len();
    if skipped == 0 { (start.min(end), end) } else { (start.min(end) + indent + skipped, end) }
}

/// Returns the text and the columns of each row of the block, or `None` where the comment is not a plain `/** */`.
fn source_rows(lines: &[String], comments: &BTreeMap<usize, Comment>, block: &[usize]) -> Option<Vec<Edited>> {
    if block.iter().any(|number| comments.get(number).is_none_or(|comment| comment.after_code.is_some())) {
        return None;
    }
    let mut rows = Vec::with_capacity(block.len());
    for (index, &number) in block.iter().enumerate() {
        let line = lines.get(number - 1)?;
        let from = if index == 0 {
            // `scanDocComment` takes `/**`, the stars after it and the whitespace, and an empty comment ends there.
            let open = line.find("/**")? + 3;
            let rest = &line[open..];
            let stars = rest.len() - rest.trim_start_matches('*').len();
            if rest[stars..].starts_with('/') {
                return None;
            }
            let after = &rest[stars..];
            open + stars + (after.len() - after.trim_start_matches(parser::is_whitespace).len())
        } else {
            0
        };
        // A closing `*/` inside a row before the last one means that the block holds more than one comment.
        if index + 1 < block.len() && line[from..].contains("*/") {
            return None;
        }
        let (start, end) = trim_line(line, from);
        let text = &line[start..end];
        rows.push((text.to_string(), places_of(text, start)));
    }
    Some(rows)
}

/// This format reader reads Java block Javadoc comments (`/** */`).
pub(crate) struct Javadoc;

impl DocFormat for Javadoc {
    fn languages(&self) -> &'static [Language] {
        &[Language::Java]
    }

    fn markers(&self) -> &'static [&'static str] {
        &["/**"]
    }

    /// Reads the lines as the tokenizer of javac hands them to `DocCommentParser`.
    fn source_text(
        &self,
        lines: &[String],
        comments: &BTreeMap<usize, Comment>,
        block: &[usize],
    ) -> Option<Vec<Edited>> {
        source_rows(lines, comments, block)
    }

    fn read(&self, rows: &mut [Row], tags: &Tags, _style: DocStyle) {
        read_javadoc(rows, tags);
    }

    fn clean(&self, _text: &str, _columns: &[Option<u32>]) -> Option<Edited> {
        // `read` has already removed the markup of the inline tags and of the HTML.
        None
    }
}

/// This format reader reads Java Markdown doc comments (`///`, JEP 467).
pub(crate) struct JavadocMarkdown;

impl DocFormat for JavadocMarkdown {
    fn languages(&self) -> &'static [Language] {
        &[Language::Java]
    }

    fn markers(&self) -> &'static [&'static str] {
        &["///"]
    }

    fn read(&self, rows: &mut [Row], tags: &Tags, _style: DocStyle) {
        read_markdown_javadoc(rows, tags);
    }

    fn clean(&self, text: &str, columns: &[Option<u32>]) -> Option<Edited> {
        clean_markdown_javadoc(text, columns)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::comments::doc_formats::testing::applied;
    use crate::document::places_of;

    fn row(number: usize, text: &str, marker: &str) -> Row {
        let cols = places_of(text, 0);
        Row::new(number, text.to_string(), cols, marker)
    }

    #[test]
    fn classifies_javadoc_tags_html_and_code_blocks() {
        let tags = Tags::default();
        let mut rows = vec![
            row(1, "  Does a thing.", "/**"),
            row(2, "  <p>More text.", "/**"),
            row(3, "  <table>", "/**"),
            row(4, "  <tr><td>A</td></tr>", "/**"),
            row(5, "  <h2>Heading</h2>", "/**"),
            row(6, "  <pre>{@code", "/**"),
            row(7, "      int x = 1;", "/**"),
            row(8, "  }</pre>", "/**"),
            row(9, "  @param key   The key.", "/**"),
            row(10, "  @serialField name String The field.", "/**"),
            row(11, "  @serial include", "/**"),
            row(12, "  @see Other#read", "/**"),
        ];
        read_javadoc(&mut rows, &tags);

        assert_eq!(rows[0].role, None);
        assert_eq!(rows[0].text, "Does a thing.");
        assert_eq!(rows[1].role, Some(Role::Prose));
        assert_eq!(&rows[1].text[rows[1].start..], "More text.");
        assert!(rows[1].begin);

        assert_eq!(rows[2].role, Some(Role::Markup));
        assert_eq!(rows[3].role, Some(Role::Markup));
        // A heading is a Markdown heading.
        assert_eq!(rows[4].role, Some(Role::Prose));
        assert_eq!(rows[4].text, "## Heading");
        // `<pre>{@code` and `}</pre>` are tags of markup, and the lines between them are the code.
        assert_eq!(rows[5].role, Some(Role::Markup));
        assert_eq!(rows[6].role, Some(Role::Code));
        assert_eq!(rows[7].role, Some(Role::Markup));

        assert_eq!(rows[8].role, Some(Role::Prose));
        assert_eq!(&rows[8].text[rows[8].start..], "The key.");
        assert!(rows[8].tagged);

        assert_eq!(rows[9].role, Some(Role::Prose));
        assert_eq!(&rows[9].text[rows[9].start..], "The field.");

        assert_eq!(rows[10].role, Some(Role::Markup));
        assert_eq!(rows[11].role, Some(Role::Markup));
    }

    #[test]
    fn cleans_inline_tags_html_and_nested_links_with_unicode() {
        let tags = Tags::default();
        let line = "Reads \u{03b1} {@link Map#get(Object, int) the {@code map}} and <code>\u{03b2}</code> <b>here</b>.";
        let cols = places_of(line, 0);
        let mut rows = vec![Row::new(1, line.to_string(), cols, "/**")];
        read_javadoc(&mut rows, &tags);

        let (cleaned, out_cols) = (&rows[0].text, &rows[0].columns);
        assert_eq!(cleaned, "Reads \u{03b1} the `map` and `\u{03b2}` here.");
        assert_eq!(out_cols.len(), cleaned.len());
        assert_eq!(out_cols[0], Some(0));
        assert_eq!(out_cols[cleaned.find("here").unwrap_or(0)], places_of(line, 0)[line.find("here").unwrap_or(0)]);

        let idx_line = "See {@index \"search term\" desc} and {@docRoot}/x and {@value #MAX}.";
        let idx_cols = places_of(idx_line, 0);
        let (idx_cleaned, idx_out_cols) = applied(
            |text, columns| {
                let mut line = Line::new(text, columns);
                clean_javadoc_line(&mut line);
                line.into_edited()
            },
            idx_line,
            &idx_cols,
        );
        assert_eq!(idx_cleaned, "See \"search term\" and /x and `#MAX`.");
        assert_eq!(idx_out_cols.len(), idx_cleaned.len());
    }

    #[test]
    fn reads_and_cleans_markdown_javadoc() {
        let tags = Tags::default();
        let mut rows = vec![
            row(1, "  Reads [Map#get(Object)] and [the list][List].", "///"),
            row(2, "  <ul>", "///"),
            row(3, "  ", "///"),
            row(4, "  [Name]: https://example.org/name", "///"),
            row(5, "  ", "///"),
            row(6, "      @param x in code", "///"),
            row(7, "  @param key The key.", "///"),
        ];
        read_markdown_javadoc(&mut rows, &tags);

        assert_eq!(rows[1].role, Some(Role::Markup));
        assert_eq!(rows[3].role, Some(Role::Markup));
        assert_eq!(rows[5].role, Some(Role::Code));
        assert_eq!(rows[6].role, Some(Role::Prose));
        assert_eq!(&rows[6].text[rows[6].start..], "The key.");

        let (cleaned, out_cols) = applied(clean_markdown_javadoc, &rows[0].text, &rows[0].columns);
        assert_eq!(cleaned, "Reads `Map#get(Object)` and the list.");
        assert_eq!(out_cols.len(), cleaned.len());

        let escaped = r"Reads `[Map]`, \[Map\], [String#copyValueOf(char\[\])], and [a](https://example.org).";
        let esc_cols = places_of(escaped, 0);
        let (esc_cleaned, esc_out_cols) = applied(clean_markdown_javadoc, escaped, &esc_cols);
        assert_eq!(
            esc_cleaned,
            r"Reads `[Map]`, \[Map\], `String#copyValueOf(char\[\])`, and [a](https://example.org)."
        );
        assert_eq!(esc_out_cols.len(), esc_cleaned.len());
    }

    mod javadoc_tests {
        use crate::comments::doc_formats::doxygen::fixtures::{TestResult, block, prose_of, tags};
        use crate::text::Tags;

        fn check(lines: &[&str], expected: &[&str]) -> TestResult {
            let text = block("/**", lines) + "int f() {}\n";
            assert_eq!(prose_of("A.java", &text, &Tags::default())?, expected, "{lines:?}");
            Ok(())
        }

        #[test]
        fn the_head_of_each_block_tag_is_not_prose_and_the_description_is() -> TestResult {
            let heads = [
                ("@param name ", "The name."),
                ("@param <T> ", "The type."),
                ("@return ", "The count of rows."),
                ("@throws IOException ", "If the read fails."),
                ("@exception java.io.IOException ", "If the read fails."),
                ("@deprecated ", "Use the new reader."),
                ("@apiNote ", "The note."),
                ("@implSpec ", "The spec."),
                ("@implNote ", "The note."),
                ("@serialData ", "The data."),
                ("@serial ", "The field."),
                ("@serialField name String ", "The field."),
                ("@provides java.sql.Driver ", "The driver."),
                ("@uses java.sql.Driver ", "The driver."),
            ];
            for (head, description) in heads {
                check(&["Does a thing.", "", &format!("{head}{description}")], &["Does a thing.", description])?;
            }
            Ok(())
        }

        #[test]
        fn a_block_tag_with_no_description_is_not_prose() -> TestResult {
            let lines = [
                "@see Other#read(int)",
                "@see \"The Book\"",
                "@see <a href=\"x.html\">The page</a>",
                "@since 1.5",
                "@author A Person",
                "@version 2",
                "@hidden",
                "@serial include",
                "@serial exclude",
                "@spec https://example.org/spec The spec",
                "@unknown value",
            ];
            for line in lines {
                check(&["Does a thing.", "", line], &["Does a thing."])?;
            }
            Ok(())
        }

        #[test]
        fn the_indent_of_a_tag_text_is_no_code() -> TestResult {
            check(
                &["@param key     the key that the map reads,", "           wrapped over", "           three lines."],
                &["the key that the map reads,\nwrapped over\nthree lines."],
            )?;
            check(&["Does a thing.", "", "    An indented paragraph."], &["Does a thing.\n\nAn indented paragraph."])
        }

        #[test]
        fn an_inline_tag_is_code_or_a_link_and_each_text_is_prose() -> TestResult {
            let cases = [
                ("Reads {@code key} twice.", "Reads `key` twice."),
                ("Reads {@code Map<String, List<Integer>>} twice.", "Reads `Map<String, List<Integer>>` twice."),
                ("Reads {@literal <T>} twice.", "Reads <T> twice."),
                ("Reads {@link Map} twice.", "Reads `Map` twice."),
                ("Reads {@link Map#get(Object, int)} twice.", "Reads `Map#get(Object, int)` twice."),
                ("Reads {@link #get() the getter} twice.", "Reads the getter twice."),
                ("Reads {@linkplain Map the map} twice.", "Reads the map twice."),
                ("Reads {@linkplain Map} twice.", "Reads `Map` twice."),
                ("Is {@value #MAX} at most.", "Is `#MAX` at most."),
                ("{@inheritDoc}", ""),
                ("Reads {@docRoot}/x twice.", "Reads /x twice."),
                ("Reads {@index term} twice.", "Reads term twice."),
                ("Reads {@systemProperty user.home} twice.", "Reads `user.home` twice."),
                ("{@summary Reads the rows.} More text.", "Reads the rows. More text."),
                ("Reads {@link Map the {@code map}} twice.", "Reads the `map` twice."),
                ("Reads <b>two</b> <code>rows</code> <a href=\"x.html\">here</a>.", "Reads two `rows` here."),
                ("Reads&nbsp;two &lt;rows&gt; &amp; &#92;u &#x41;.", "Reads&nbsp;two <rows> & \\u A."),
            ];
            for (line, expected) in cases {
                let want: &[&str] = if expected.is_empty() { &[] } else { &[expected] };
                check(&[line], want)?;
            }
            Ok(())
        }

        #[test]
        fn code_is_code() -> TestResult {
            let blocks = [
                ("<pre>", "int x = 1;", "</pre>"),
                ("<pre>{@code", "    int x = 1;", "}</pre>"),
                ("<pre class=\"x\">", "int x = 1;", "</PRE>"),
                ("{@snippet :", "  foo(bar { });", "}"),
                ("{@code", "  int x = 1;", "}"),
                ("{@snippet file=\"X.java\" region=\"r\"}", "", ""),
            ];
            for (opener, content, closer) in blocks {
                check(&["Does a thing.", opener, content, closer, "", "Then more."], &["Does a thing.", "Then more."])?;
            }
            Ok(())
        }

        #[test]
        fn the_html_that_holds_no_text_is_markup() -> TestResult {
            check(
                &[
                    "Does a thing.",
                    "<p>",
                    "More text.",
                    "<ul>",
                    "<li>One.",
                    "<li>Two.",
                    "</ul>",
                    "<h2>Heading</h2>",
                    "Last.",
                ],
                &["Does a thing.", "More text.", "One.", "Two.", "## Heading\nLast."],
            )?;
            check(&["Does a thing.", "<p>More text,", "and more."], &["Does a thing.", "More text,\nand more."])
        }

        #[test]
        fn a_line_of_a_table_is_markup() -> TestResult {
            check(
                &[
                    "Does a thing.",
                    "<table>",
                    "<tr><td>H</td><td>hours</td></tr>",
                    "<tr>",
                    "<td>d</td>",
                    "</tr>",
                    "</table>",
                ],
                &["Does a thing."],
            )
        }

        #[test]
        fn a_tag_of_the_project_applies_in_a_doc_comment() -> TestResult {
            let text = "/**\n * Does a thing.\n * @contract the thing that the code\n * holds.\n */\nint f() {}\n";
            let config = tags(&[], &["contract"]);
            assert_eq!(prose_of("A.java", text, &config)?, ["Does a thing.", "the thing that the code\nholds."]);
            assert_eq!(prose_of("A.java", text, &Tags::default())?, ["Does a thing.", "holds."]);
            Ok(())
        }

        #[test]
        fn the_other_comments_of_java_have_no_tags() -> TestResult {
            let tags = Tags::default();
            assert_eq!(prose_of("A.java", "// @param x the value\nint f() {}\n", &tags)?, ["@param x the value"]);
            assert_eq!(prose_of("A.java", "/* @return the value */\nint f() {}\n", &tags)?, ["@return the value"]);
            Ok(())
        }
    }

    /// Each test names the javac function that decides the case.
    /// The reader parses the comment as `DocCommentParser` does.
    mod javac_tests {
        use super::*;
        use crate::comments::doc_formats::doxygen::fixtures::{TestResult, block, prose_of};
        use crate::text::Tags;

        fn check(lines: &[&str], expected: &[&str]) -> TestResult {
            let text = block("/**", lines) + "int f() {}\n";
            assert_eq!(prose_of("A.java", &text, &Tags::default())?, expected, "{lines:?}");
            Ok(())
        }

        /// Returns the role of each line and the text of the prose from `start`, after `read_javadoc`.
        fn roles(lines: &[&str]) -> Vec<(Option<Role>, String)> {
            let mut rows: Vec<Row> = lines.iter().enumerate().map(|(at, line)| row(at + 1, line, "/**")).collect();
            read_javadoc(&mut rows, &Tags::default());
            rows.iter().map(|row| (row.role, row.text[row.start..].to_string())).collect()
        }

        #[test]
        fn a_tag_at_the_start_of_a_line_is_a_tag_in_pre() {
            // `DocCommentParser.blockContent` ends the text at `@` after a newline, and it knows no `<pre>`.
            // The lines after the tag are the text of the tag, which `</pre>` closes.
            let found = roles(&["<pre>", "@Override", "void f() {}", "</pre>"]);
            assert_eq!(found[0].0, Some(Role::Markup));
            assert_eq!(found[1].0, Some(Role::Markup));
            assert_eq!(found[2].0, Some(Role::Code));
            assert_eq!(found[3].0, Some(Role::Markup));
            // `{@code}` hides an `@` at the start of a line: `inlineText` reads to the closing brace.
            let found = roles(&["<pre>{@code", "@Override", "void f() {}", "}</pre>"]);
            assert_eq!(found[2].0, Some(Role::Code));
        }

        #[test]
        fn an_html_comment_is_markup_over_any_number_of_lines() -> TestResult {
            // `DocCommentParser.html` reads `<!--` up to `-->` as a comment node.
            check(&["Does a thing.", "<!-- a note,", "not for the reader -->", "More."], &["Does a thing.", "More."])?;
            check(&["Does a thing.", "<!-- <pre> -->", "Still text."], &["Does a thing.", "Still text."])
        }

        #[test]
        fn an_inline_tag_runs_over_lines() -> TestResult {
            // `DocCommentParser.inlineTag` and `inlineContent` read the label up to the closing brace on a later line.
            check(&["Reads {@link Map#get(Object)", "the getter} twice."], &["Reads \nthe getter twice."])?;
            // The lines of a `{@code}` that spans lines are code.
            check(&["Reads {@code", "  key", "} twice."], &["Reads", "twice."])
        }

        #[test]
        fn an_html_tag_runs_over_lines() -> TestResult {
            // `DocCommentParser.htmlAttrs` reads the attributes of a start tag over lines.
            check(&["See <a href=", "\"x.html\">the page</a> for more."], &["See \nthe page for more."])
        }

        #[test]
        fn a_tag_name_is_case_sensitive_and_has_more_than_letters() -> TestResult {
            // `readTagName` and `createTagParsers` of `DocCommentParser` do not know `Code` and `code_y`.
            // So their text is text.
            check(&["Reads {@Code key} and {@code_y two} twice."], &["Reads key and two twice."])
        }

        #[test]
        fn an_escape_at_the_start_of_a_line_is_no_tag() -> TestResult {
            // `blockContent` of `DocCommentParser` reads `@@` and `@*` after a newline as one character of text.
            check(&["Does a thing.", "@@Escaped at sign here."], &["Does a thing.\n@Escaped at sign here."])
        }

        #[test]
        fn an_element_starts_a_block_by_blocktype_of_htmltag() -> TestResult {
            // `BlockType` of `HtmlTag` makes `section` a block and `br` inline.
            check(&["Does a thing.", "<section>More text."], &["Does a thing.", "More text."])?;
            check(&["Does a thing.", "<br>More text."], &["Does a thing.\nMore text."])?;
            let found = roles(&["<section>More text."]);
            assert_eq!(found[0], (Some(Role::Prose), "More text.".to_string()));
            Ok(())
        }

        #[test]
        fn an_unknown_element_is_markup() -> TestResult {
            // `DocCommentParser.html` reads any identifier as an element name.
            check(&["Reads <nav>the</nav> <foo>rows</foo>."], &["Reads the rows."])
        }

        #[test]
        fn the_head_of_a_tag_is_what_its_parser_reads() -> TestResult {
            // `@throws` reads a reference with `reference`, which skips the spaces inside `<>` and `()`.
            check(&["Does a thing.", "", "@throws Foo<A, B> If it fails."], &["Does a thing.", "If it fails."])?;
            check(&["Does a thing.", "", "@see #get(int, String) The getter."], &["Does a thing."])?;
            // The value of `@see` and `@since` is markup to the end of the tag, by the rule of Tersely (ADR 22).
            check(&["Does a thing.", "", "@see Other", "  and its second line.", "@since 1.2"], &["Does a thing."])?;
            // `ReferenceParser.parse` rejects the reference `{@code`.
            // So the tag is an `ErroneousTree`, whose text is the source text as it is.
            check(&["Does a thing.", "", "@throws {@code Foo} if bad."], &["Does a thing.", "{@code Foo} if bad."])?;
            // A keyword is no identifier: `ReferenceParser.parseType`.
            check(&["Does a thing.", "", "@exception throws a failure."], &["Does a thing.", "throws a failure."])
        }

        #[test]
        fn literal_is_text_and_a_snippet_has_code_in_its_body() -> TestResult {
            // `{@literal}` shows its text as text, and `{@snippet}` reads its attributes up to the colon.
            check(&["Reads {@literal a < b} twice."], &["Reads a < b twice."])?;
            check(
                &["Does a thing.", "{@snippet file=\"X.java\" :", "  foo(bar);", "}", "", "Then more."],
                &["Does a thing.", "Then more."],
            )
        }

        #[test]
        fn the_doclet_shows_an_entity_and_an_escape_as_one_character() -> TestResult {
            // `entity()` and the escapes of `blockContent` give one node, and the HTML shows one character for it.
            check(&["Reads &lt;a&gt; &amp; {@@ and &foo; and &#x3b1;."], &["Reads <a> & {@ and &foo; and \u{3b1}."])?;
            // An entity in code is code.
            check(&["Reads {@code &lt;} twice."], &["Reads `&lt;` twice."])
        }

        #[test]
        fn the_tokenizer_drops_all_stars_of_the_comment() -> TestResult {
            // `trimJavadocComment` and `trimEndOfComment` of `JavaTokenizer` drop every leading star and every star
            // before the closing slash.
            let text = "/** endianness **/\nint f() {}\n";
            assert_eq!(prose_of("A.java", text, &Tags::default())?, ["endianness"]);
            let text = "/**\n *** Utilities for the thing\n *   more text.\n **/\nint f() {}\n";
            assert_eq!(prose_of("A.java", text, &Tags::default())?, ["Utilities for the thing\nmore text."]);
            Ok(())
        }

        #[test]
        fn a_line_of_inline_code_stays_in_its_paragraph() -> TestResult {
            // A complete `{@code}` on its own line is a part of the text that surrounds it.
            check(&["Reads", "{@code Map}", "twice."], &["Reads\n`Map`\ntwice."])
        }
    }

    mod java_markdown_tests {
        use crate::comments::doc_formats::doxygen::fixtures::{TestResult, block, classified_of, prose_of, tags};
        use crate::text::Tags;

        fn check(lines: &[&str], expected: &[&str]) -> TestResult {
            let text = block("///", lines) + "int f() {}\n";
            assert_eq!(prose_of("A.java", &text, &Tags::default())?, expected, "{lines:?}");
            Ok(())
        }

        #[test]
        fn the_head_of_each_block_tag_is_not_prose_and_the_description_is() -> TestResult {
            let heads = [
                ("@param name ", "The name."),
                ("@param <T> ", "The type."),
                ("@return ", "The count of rows."),
                ("@throws IOException ", "If the read fails."),
                ("@exception java.io.IOException ", "If the read fails."),
                ("@deprecated ", "Use the new reader."),
                ("@implSpec ", "The spec."),
                ("@serialField name String ", "The field."),
            ];
            for (head, description) in heads {
                check(&["Does a thing.", "", &format!("{head}{description}")], &["Does a thing.", description])?;
            }
            Ok(())
        }

        #[test]
        fn a_block_tag_with_no_description_is_not_prose() -> TestResult {
            for line in ["@see Other#read(int)", "@since 1.5", "@author A Person", "@hidden", "@serial include"] {
                check(&["Does a thing.", "", line], &["Does a thing."])?;
            }
            Ok(())
        }

        #[test]
        fn the_text_of_a_tag_continues_on_the_next_lines() -> TestResult {
            check(
                &["@param key the key that the map reads,", "        wrapped over", "        three lines."],
                &["the key that the map reads,\n        wrapped over\n        three lines."],
            )
        }

        #[test]
        fn a_link_an_inline_tag_and_html_are_code_or_text() -> TestResult {
            let cases = [
                ("Reads [Map] twice.", "Reads `Map` twice."),
                ("Reads [java.util.List] twice.", "Reads `java.util.List` twice."),
                ("Reads [String#chars()] twice.", "Reads `String#chars()` twice."),
                ("Reads [#size()] twice.", "Reads `#size()` twice."),
                ("Reads [java.base/] twice.", "Reads `java.base/` twice."),
                ("Reads [String#copyValueOf(char\\[\\])] twice.", "Reads `String#copyValueOf(char\\[\\])` twice."),
                ("Reads [the list][List] twice.", "Reads the list twice."),
                ("Reads [the `java.util` package][java.util] twice.", "Reads the `java.util` package twice."),
                ("Reads [a page](https://example.org) twice.", "Reads [a page](https://example.org) twice."),
                ("Reads `[Map]` twice.", "Reads `[Map]` twice."),
                ("Reads {@code key} twice.", "Reads `key` twice."),
                ("Reads {@link #get() the getter} twice.", "Reads the getter twice."),
                ("Reads {@link Map} twice.", "Reads `Map` twice."),
                ("{@inheritDoc}", ""),
                ("Reads <b>two</b> <code>rows</code> <a href=\"x.html\">here</a>.", "Reads two `rows` here."),
            ];
            for (line, expected) in cases {
                let want: &[&str] = if expected.is_empty() { &[] } else { &[expected] };
                check(&[line], want)?;
            }
            Ok(())
        }

        #[test]
        fn code_is_code() -> TestResult {
            let blocks: [&[&str]; 6] = [
                &["```java", "@Override", "int x = 1;", "```"],
                &["~~~", "int x = 1;", "~~~"],
                &["    @Override", "    int x = 1;"],
                &["{@snippet :", "  foo(bar { });", "}"],
                &["{@code", "  int x = 1;", "}"],
                &["<pre>", "int x = 1;", "</pre>"],
            ];
            for lines in blocks {
                let mut all = vec!["Does a thing.", ""];
                all.extend_from_slice(lines);
                all.extend(["", "Then more."]);
                check(&all, &["Does a thing.", "Then more."])?;
            }
            Ok(())
        }

        #[test]
        fn a_tag_is_no_tag_in_code() -> TestResult {
            check(&["Does a thing.", "", "    @param x in code", "", "More."], &["Does a thing.", "More."])?;
            check(&["Does a thing.", "", "```", "@return in code", "```", "", "More."], &["Does a thing.", "More."])
        }

        #[test]
        fn the_indent_that_all_lines_share_means_nothing() -> TestResult {
            let text = "///     Does a thing.\n///     More.\nint f() {}\n";
            assert_eq!(prose_of("A.java", text, &Tags::default())?, ["Does a thing.\nMore."]);
            Ok(())
        }

        #[test]
        fn an_indented_list_is_prose() -> TestResult {
            let lines = ["Does a thing:", "", " - The first item,", "   continued here.", " - The second item."];
            let text = block("///", &lines) + "int f() {}\n";
            assert!(classified_of("A.java", &text, &Tags::default())?.not_prose.is_empty());
            assert_eq!(
                prose_of("A.java", &text, &Tags::default())?,
                ["Does a thing:\n\n - The first item,\n   continued here.\n - The second item."]
            );
            Ok(())
        }

        #[test]
        fn a_tag_of_the_project_applies_in_a_doc_comment() -> TestResult {
            let text = "/// Does a thing.\n/// @contract the thing that the code\n/// holds.\nint f() {}\n";
            let config = tags(&[], &["contract"]);
            assert_eq!(prose_of("A.java", text, &config)?, ["Does a thing.", "the thing that the code\nholds."]);
            Ok(())
        }
    }
}
