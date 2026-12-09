// SPDX-License-Identifier: MIT AND Apache-2.0
//! This module reads Scaladoc comments (`/** */`).
//!
//! This file ports code of Scala 3 and Scala 2 (Apache License 2.0), and Tersely changed it.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use fancy_regex::{Captures as FancyCaptures, Regex as FancyRegex};
use regex::Regex;

use crate::extract::comments::doc_formats::cmark::{Tool, body_roles};
use crate::extract::comments::doc_formats::commonmark::indent_of;
use crate::extract::comments::doc_formats::inline::{
    Closer, Edit, Line, Scanner, decide_tag, outside_spans, outside_spans_plain, scan_row,
};
use crate::extract::comments::doc_formats::{DocFormat, DocStyle, Edited, Role, Row, ScaladocStyle, html};
use crate::extract::comments::extract::{Comment, Language};
use crate::extract::document::places_of;
use crate::extract::text::{DocTag, Tags, match_tag};

/// Returns how many words of a block tag the head holds, or `None` when the whole tag line is markup.
/// `MarkupConversion.parse` in `Comments.scala` of Scala 3 Scaladoc renders `param`, `tparam`, `throws` and `groupdesc`
/// as text after the name that the tag keys.
/// It renders `return`, `todo`, `deprecated`, `note`, `example`, `constructor` and `shortDescription` as text.
/// The value of `author`, `version`, `since` and `see` is a name, a version or a reference.
/// Scaladoc renders those too, and ADR 22 of Tersely makes such a value markup in every format.
/// The value of `group` (`markupToString`), `groupprio` (`toInt`), `groupname` (the title of a group), and
/// `hideImplicitConversion` is an identifier, a number or a label.
/// `removeSections` in `dotc/core/Comments.scala` takes `define` and `usecase` out of the body.
/// `Preparser.preparse` reads no other tag into the comment: `inheritanceDiagram`, `contentDiagram`, `template`,
/// `documentable`, `syntax`.
/// `CommentFactoryBase.scala` of Scala 2 Scaladoc builds the same comment from the same tags.
fn prose_tag_words(name: &str) -> Option<usize> {
    match name {
        "param" | "tparam" | "throws" | "groupdesc" => Some(1),
        "return" | "note" | "example" | "todo" | "deprecated" | "constructor" | "shortDescription" => Some(0),
        _ => None,
    }
}

static OPENER_RE: LazyLock<FancyRegex> = LazyLock::new(|| {
    crate::extract::compile_fancy_regex(r"(?i:(?P<wiki>\{\{\{)|(?P<pre><pre\b[^>]*>)|\{@(?:code|literal)(?![A-Za-z]))")
});

static END_WIKI_RE: LazyLock<Regex> = LazyLock::new(|| crate::extract::compile_regex(r"\}\}\}"));

static LINK_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::extract::compile_regex(r"\[\[(?P<name>[^\s\[\]]+)(?:\s+(?P<text>[^\[\]]*?))?\s*\]\]"));

static VARIABLE_RE: LazyLock<FancyRegex> = LazyLock::new(|| {
    crate::extract::compile_fancy_regex(r"(?<!\\)\$(?:\{(?P<braced>[A-Za-z_]\w*)\}|(?P<bare>[A-Za-z_]\w*))")
});

fn closer_of(found: &FancyCaptures<'_, str>) -> Closer {
    if found.name("wiki").is_some() {
        Closer::Plain(&END_WIKI_RE)
    } else if found.name("pre").is_some() {
        Closer::Plain(&html::END_PRE_RE)
    } else {
        Closer::Braces { depth: 1 }
    }
}

/// The tags that `HTML_TAG_RE` finds at the start of a row when `Cleaner.cleanHtml` of Scala 3 Scaladoc replaces them.
/// `SafeHtml.TagNames` in `SafeHtml.scala` lists the tags that stay.
const SAFE_TAGS: &[&str] = &[
    "a",
    "abbr",
    "address",
    "area",
    "blockquote",
    "br",
    "b",
    "caption",
    "cite",
    "code",
    "col",
    "colgroup",
    "dd",
    "del",
    "dfn",
    "em",
    "hr",
    "img",
    "ins",
    "i",
    "kbd",
    "label",
    "legend",
    "pre",
    "q",
    "samp",
    "small",
    "span",
    "strong",
    "sub",
    "sup",
    "table",
    "tbody",
    "td",
    "tfoot",
    "th",
    "thead",
    "tr",
    "var",
];

static HTML_TAG_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::extract::compile_regex(r"\A\s*<(?P<close>/?)(?P<name>[A-Za-z][A-Za-z0-9]*)(?:\s[^>]*)?>"));

/// The state of a row after the tags that the cleaner replaces have left its start.
struct Lead {
    /// The byte where the text that the tool keeps starts.
    start: usize,
    /// Whether the cleaner wrote a line break for one of the tags.
    /// It writes one for `<p>`, `<div>`, `<h1>` to `<h6>`, their closers, and `<li>`.
    breaks: bool,
}

/// The tags that `DangerousTags` in `CommentFactoryBase.scala` of Scala 2 Scaladoc replaces.
const DANGEROUS_TAGS: &[&str] = &["div", "ol", "ul", "li", "h1", "h2", "h3", "h4", "h5", "h6", "p"];

/// Replaces the tags at the start of `text` as the cleaner of the tool does.
/// In Markdown, `cleanHtml` in `Cleaner.scala` of Scala 3 drops each tag that is not in `SAFE_TAGS`.
/// In wiki, `htmlReplacement` of Scala 2 replaces `DANGEROUS_TAGS` only.
/// Some of them write a line break.
fn lead_of(text: &str, syntax: Syntax) -> Lead {
    let mut start = 0;
    let mut breaks = false;
    while let Some(found) = HTML_TAG_RE.captures(&text[start..]) {
        let (Some(whole), Some(name)) = (found.get(0), found.name("name")) else {
            break;
        };
        let name = name.as_str();
        let closing = !found["close"].is_empty();
        let replaced = match syntax {
            Syntax::Markdown => !SAFE_TAGS.contains(&name),
            Syntax::Wiki => DANGEROUS_TAGS.contains(&name),
        };
        if !replaced {
            break;
        }
        let heading = name.len() == 2 && name.starts_with('h') && name.as_bytes()[1].is_ascii_digit();
        // `case "p" | "div"`, `"h1"` to `"h6"`, `"/h1"` to `"/h6"`, and `"li"` write line breaks.
        breaks |= matches!((closing, name), (false, "p" | "div" | "li")) || heading;
        start += whole.end();
    }
    Lead { start, breaks }
}

/// Reports whether the line `text` contains a fence of the pre-parser, a run of three backticks.
/// `CodeBlockStartRegex` and `CodeBlockEndRegex` in `Regexes` of Scala 3 Scaladoc match it anywhere in a line.
fn has_fence(text: &str) -> bool {
    text.contains("```")
}

/// The syntax that a Scaladoc tool reads the text of a comment in.
/// `-comment-syntax` of Scala 3 Scaladoc selects it, and Scala 2 Scaladoc reads the wiki syntax only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Syntax {
    Markdown,
    Wiki,
}

impl Syntax {
    /// Returns how many blanks `CleanCommentLine` removes after the star.
    /// `Regexes.scala` of Scala 3 has `\*\s?\s?` and `CommentFactoryBase.scala` of Scala 2 has `\*\s?`.
    fn blanks(self) -> usize {
        match self {
            Self::Markdown => 2,
            Self::Wiki => 1,
        }
    }
}

/// Returns the text and the columns of each row of the block comment `block`, as `Cleaner.clean` gives them.
/// The tool removes `/*` and `*/` of the whole comment.
/// It removes the white space that ends each line.
/// Then it removes the star and the blanks after it from each line (`CleanCommentLine`).
/// A line without a star keeps its indent, which the extraction of the rows does not keep.
fn source_rows(
    syntax: Syntax,
    lines: &[String],
    comments: &BTreeMap<usize, Comment>,
    block: &[usize],
) -> Option<Vec<Edited>> {
    if block.iter().any(|number| comments.get(number).is_none_or(|comment| comment.after_code.is_some())) {
        return None;
    }
    let source: Vec<&str> =
        block.iter().map(|&number| lines.get(number - 1).map(String::as_str)).collect::<Option<_>>()?;
    let open = source.first()?.find("/*")? + 2;
    let close = source.last()?.trim_end().strip_suffix("*/").map(str::len)?;
    let mut rows = Vec::with_capacity(source.len());
    for (at, line) in source.iter().enumerate() {
        let from = if at == 0 { open } else { 0 };
        let to = if at + 1 == source.len() { close } else { line.len() };
        if from > to {
            return None;
        }
        let kept = line[from..to].trim_end_matches(|c: char| c.is_ascii_whitespace());
        let indent = kept.len() - kept.trim_start_matches(|c: char| c.is_ascii_whitespace()).len();
        let start = match kept[indent..].strip_prefix('*') {
            Some(after) => {
                let spaces = after.chars().take(syntax.blanks()).take_while(char::is_ascii_whitespace).count();
                indent + 1 + spaces
            }
            None => 0,
        };
        let text = &kept[start..];
        rows.push((text.to_string(), places_of(text, from + start)));
    }
    Some(rows)
}

/// One part of a comment that the tool parses on its own.
/// `Preparser.preparse` of Scala 3 and `parse0` of Scala 2 split the comment.
/// One part is the body before the first tag, and each tag has one part.
#[derive(Default)]
struct Part {
    /// The index of each row of the part, and the line of that row that the parser reads.
    lines: Vec<(usize, String)>,
    /// Whether the part is the text of a tag.
    tag: bool,
}

/// Classifies each row of a Scaladoc comment as prose, markup, or code.
/// The steps are the cleaner and the pre-parser that cuts the tags.
/// The parser of the syntax then reads the body and each tag.
fn read_scaladoc(rows: &mut [Row], tags: &Tags, syntax: Syntax) {
    let mut scanner = Scanner::new(&OPENER_RE, |found| Some(closer_of(found)));
    // In Scala 3, `inCodeBlock` of `Preparser.preparse` also holds while a run of backticks has opened a block.
    // No tag starts then.
    let mut fenced = false;
    let mut parts = vec![Part::default()];
    let mut in_tag = false;
    let mut heads = vec![false; rows.len()];
    for (index, row) in rows.iter_mut().enumerate() {
        let decided = row.role.is_some() || (!row.blank() && scan_row(&mut scanner, row));
        if decided {
            // A code block that the pre-parser keeps whole stands between the blocks of the text.
            if let Some(part) = parts.last_mut() {
                part.lines.push((index, "***".to_string()));
            }
            continue;
        }
        if row.blank() {
            // `Preparser.preparse` drops the empty lines of a tag, and the body keeps them.
            if !in_tag && let Some(part) = parts.last_mut() {
                part.lines.push((index, String::new()));
            }
            continue;
        }
        if !fenced
            && let Some(DocTag { sigil: '@', name, end }) = match_tag(&row.text)
            && !tags.contains(name)
        {
            // `SymbolTagRegex`, `SimpleTagRegex` and `SingleTagRegex` in `Regexes.scala` start a tag.
            decide_tag(row, end, prose_tag_words(name));
            heads[index] = true;
            in_tag = true;
            let head = if row.role == Some(Role::Prose) { row.start } else { row.text.len() };
            parts.push(Part { lines: vec![(index, row.text[head..].to_string())], tag: true });
            fenced ^= syntax == Syntax::Markdown && has_fence(&row.text[head..]);
            continue;
        }
        let lead = lead_of(&row.text, syntax);
        let rest = row.text[lead.start..].to_string();
        if rest.trim().is_empty() && (lead.start > 0 || html::is_only_html(&row.text)) {
            // A tag that the cleaner drops leaves an empty line, which ends the paragraph.
            row.markup();
            if !in_tag && let Some(part) = parts.last_mut() {
                part.lines.push((index, String::new()));
            }
            continue;
        }
        if lead.start > 0 {
            if lead.breaks {
                row.prose_from(lead.start, false);
            } else {
                row.prose_at(lead.start);
            }
        }
        if syntax == Syntax::Markdown && has_fence(&rest) {
            fenced = !fenced;
        }
        if let Some(part) = parts.last_mut() {
            part.lines.push((index, rest));
        }
    }
    for part in &parts {
        match syntax {
            Syntax::Markdown => read_markdown_part(rows, part, &heads),
            Syntax::Wiki => read_wiki_part(rows, part, &heads),
        }
    }
}

/// Gives a part the roles that the Markdown parser of Scala 3 Scaladoc gives it.
/// `MarkdownParser.parseToMarkdown` uses flexmark with the CommonMark profile.
/// `mkMarkdownOptions` adds the extensions.
fn read_markdown_part(rows: &mut [Row], part: &Part, heads: &[bool]) {
    let lines: Vec<Row> =
        part.lines.iter().map(|(index, text)| Row::new(rows[*index].number, text.clone(), Vec::new(), "/**")).collect();
    let roles = body_roles(&lines, Tool::Scaladoc);
    for ((index, _), role) in part.lines.iter().zip(roles) {
        let row = &mut rows[*index];
        match role {
            Some(Role::Code) if heads[*index] => row.tag_code(),
            Some(Role::Code) => row.role = Some(Role::Code),
            Some(Role::Markup) if !heads[*index] => row.role = Some(Role::Markup),
            // `Preparser.preparse` appends the line to the text of the tag, so the tag continues after an empty line.
            _ if row.role.is_none() && part.tag && !heads[*index] && !row.blank() => continue_tag(row),
            _ if row.role.is_none() && !row.blank() && indent_of(&row.text) > 0 => row.prose(),
            _ => {}
        }
    }
}

/// Makes the row continue the text of its tag, without an indent that the reader of Markdown reads as code.
fn continue_tag(row: &mut Row) {
    row.tag_continuation();
    if indent_of(&row.text) >= 4 {
        row.start = indent_of(&row.text);
    }
}

/// Gives a part the roles that `WikiParser` of Scala 2 Scaladoc gives it.
/// `WikiParser.block` in `CommentFactoryBase.scala` reads a code block, a title, a rule, a list, a table, and a
/// paragraph.
/// The scanner has taken the code block `{{{`.
/// A list item and a paragraph are prose, and a line with any indent is text: the wiki has no indented code.
fn read_wiki_part(rows: &mut [Row], part: &Part, heads: &[bool]) {
    for (index, text) in &part.lines {
        let row = &mut rows[*index];
        if row.role.is_some() || heads[*index] || row.blank() {
            continue;
        }
        let base = row.text.len() - text.len();
        let trimmed = text.trim_start();
        if trimmed.starts_with('=') {
            // `block` tests `checkSkipInitWhitespace('=')`, and `title` reads the run of `=` and the text up to it.
            read_title(row, base + text.len() - trimmed.len());
        } else if trimmed.starts_with("----") {
            // `hrule` reads a line of dashes.
            row.markup();
        } else if part.tag {
            continue_tag(row);
        } else if indent_of(&row.text) > 0 {
            // The wiki gives the indent no meaning, and the reader of Markdown reads four columns as code.
            row.prose();
            if indent_of(&row.text) >= 4 {
                row.start = indent_of(&row.text);
            }
        }
    }
}

/// Reads the title that starts at byte `from` of `row`, as `WikiParser.title` does.
/// The row text becomes a Markdown heading, so that the classifier reads it as a heading.
fn read_title(row: &mut Row, from: usize) {
    let rest = &row.text[from..];
    let level = rest.len() - rest.trim_start_matches('=').len();
    let body = &rest[level..];
    let end = body.find(&"=".repeat(level)).unwrap_or(body.len());
    let text = body[..end].trim();
    if text.is_empty() {
        row.markup();
        return;
    }
    let text_start = from + level + (body.len() - body.trim_start().len());
    let text_end = text_start + text.len();
    let mut edit = Edit::new(&row.text, &row.columns);
    edit.put(&format!("{} ", "#".repeat(level.min(6))), None);
    edit.drop(text_start);
    edit.keep(text_end);
    edit.drop(row.text.len());
    if let Some((text, columns)) = edit.done() {
        row.text = text;
        row.columns = columns;
    }
    row.prose();
}

/// Removes inline tags, HTML markup, wiki links, and `@define` variables from prose.
fn clean_scaladoc(text: &str, columns: &[Option<u32>], syntax: Syntax) -> Option<Edited> {
    let mut line = Line::new(text, columns);
    html::clean_line(&mut line);
    if syntax == Syntax::Wiki {
        clean_wiki_inline(&mut line);
    }
    line.pass(|text, columns, spans| {
        let found = outside_spans_plain(text, spans, &LINK_RE);
        if found.is_empty() {
            return None;
        }
        let mut edit = Edit::new(text, columns);
        for caps in found {
            let Some(m) = caps.get(0) else {
                continue;
            };
            edit.keep(m.start());
            if let Some(label) = caps.name("text")
                && !label.as_str().is_empty()
            {
                edit.drop(label.start());
                edit.keep(label.end());
                edit.drop(m.end());
            } else if let Some(name) = caps.name("name") {
                edit.code(name.start(), name.end(), m.end());
            }
        }
        edit.done()
    });
    line.pass(|text, columns, spans| {
        let found = outside_spans(text, spans, &VARIABLE_RE);
        if found.is_empty() {
            return None;
        }
        let mut edit = Edit::new(text, columns);
        for caps in found {
            let Some(m) = caps.get(0) else {
                continue;
            };
            let Some(var) = caps.name("braced").or_else(|| caps.name("bare")) else {
                continue;
            };
            edit.keep(m.start());
            edit.code(var.start(), var.end(), m.end());
        }
        edit.done()
    });
    line.into_edited()
}

static WIKI_INLINE_RE: LazyLock<Regex> = LazyLock::new(|| {
    crate::extract::compile_regex(r"'''(?P<a>.+?)'''|''(?P<b>.+?)''|__(?P<c>.+?)__|,,(?P<d>.+?),,|\^(?P<e>[^^]+?)\^")
});

/// Removes the inline markup of the wiki syntax: bold, italic, underline, subscript and superscript.
/// `WikiParser.inline` of Scala 2 Scaladoc reads them between `'''`, `''`, `__`, `,,` and `^`.
fn clean_wiki_inline(line: &mut Line<'_>) {
    line.pass(|text, columns, spans| {
        let found = outside_spans_plain(text, spans, &WIKI_INLINE_RE);
        if found.is_empty() {
            return None;
        }
        let mut edit = Edit::new(text, columns);
        for caps in found {
            let (Some(m), Some(inner)) = (caps.get(0), ["a", "b", "c", "d", "e"].iter().find_map(|n| caps.name(n)))
            else {
                continue;
            };
            edit.keep(m.start());
            edit.drop(inner.start());
            edit.keep(inner.end());
            edit.drop(m.end());
        }
        edit.done()
    });
}

/// The Scaladoc of Scala 3 with its default syntax, Markdown.
pub(crate) struct Scaladoc;

/// The Scaladoc of Scala 2, and of Scala 3 with `-comment-syntax wiki`.
pub(crate) struct ScaladocWiki;

impl DocFormat for Scaladoc {
    fn languages(&self) -> &'static [Language] {
        &[Language::Scala]
    }

    fn markers(&self) -> &'static [&'static str] {
        &["/**"]
    }

    fn matches(&self, style: DocStyle, _lines: &[String], _block: &[usize]) -> bool {
        style.scaladoc == ScaladocStyle::Markdown
    }

    fn source_text(
        &self,
        lines: &[String],
        comments: &BTreeMap<usize, Comment>,
        block: &[usize],
    ) -> Option<Vec<Edited>> {
        source_rows(Syntax::Markdown, lines, comments, block)
    }

    fn read(&self, rows: &mut [Row], tags: &Tags, _style: DocStyle) {
        read_scaladoc(rows, tags, Syntax::Markdown);
    }

    fn clean(&self, text: &str, columns: &[Option<u32>]) -> Option<Edited> {
        clean_scaladoc(text, columns, Syntax::Markdown)
    }
}

impl DocFormat for ScaladocWiki {
    fn languages(&self) -> &'static [Language] {
        &[Language::Scala]
    }

    fn markers(&self) -> &'static [&'static str] {
        &["/**"]
    }

    fn matches(&self, style: DocStyle, _lines: &[String], _block: &[usize]) -> bool {
        style.scaladoc == ScaladocStyle::Wiki
    }

    fn source_text(
        &self,
        lines: &[String],
        comments: &BTreeMap<usize, Comment>,
        block: &[usize],
    ) -> Option<Vec<Edited>> {
        source_rows(Syntax::Wiki, lines, comments, block)
    }

    fn read(&self, rows: &mut [Row], tags: &Tags, _style: DocStyle) {
        read_scaladoc(rows, tags, Syntax::Wiki);
    }

    fn clean(&self, text: &str, columns: &[Option<u32>]) -> Option<Edited> {
        clean_scaladoc(text, columns, Syntax::Wiki)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extract::comments::doc_formats::testing::applied;
    use crate::extract::document::places_of;

    fn row(number: usize, text: &str) -> Row {
        let cols = places_of(text, 0);
        Row::new(number, text.to_string(), cols, "/**")
    }

    #[test]
    fn classifies_scaladoc_code_blocks_tags_and_indented_text() {
        let tags = Tags::default();
        let mut rows = vec![
            row(1, "Does a thing."),
            row(2, "  Details"),
            row(3, "  {{{"),
            row(4, "  val x = 1"),
            row(5, "  }}}"),
            row(6, "  Reads {{{x}}} twice."),
            row(7, "  @tparam T The type."),
            row(8, "  @define coll collection"),
            row(9, "  "),
            row(10, "        indented_code()"),
        ];
        read_scaladoc(&mut rows, &tags, Syntax::Markdown);

        assert_eq!(rows[0].role, None);

        assert_eq!(rows[2].role, Some(Role::Code));
        assert_eq!(rows[3].role, Some(Role::Code));
        assert_eq!(rows[4].role, Some(Role::Code));
        assert_eq!(rows[5].text, "  Reads `x` twice.");

        assert_eq!(rows[6].role, Some(Role::Prose));
        assert_eq!(&rows[6].text[rows[6].start..], "The type.");
        assert_eq!(rows[7].role, Some(Role::Markup));
        // Four blanks that follow a blank row make code in Markdown.
        assert_eq!(rows[9].role, Some(Role::Code));
    }

    #[test]
    fn cleans_links_variables_and_unicode_columns() {
        let text = "Reads \u{03b1} [[scala.Option]], [[Option the option]], $coll, ${coll}, \\$coll, and `[[Keep]]`.";
        let cols = places_of(text, 0);
        let (cleaned, out_cols) = applied(|t, c| clean_scaladoc(t, c, Syntax::Markdown), text, &cols);
        assert_eq!(cleaned, "Reads \u{03b1} `scala.Option`, the option, `coll`, `coll`, \\$coll, and `[[Keep]]`.");
        assert_eq!(out_cols.len(), cleaned.len());

        let blank_label = "See [[Foo   ]] here.";
        let blank_cols = places_of(blank_label, 0);
        let (blank_cleaned, blank_out_cols) =
            applied(|t, c| clean_scaladoc(t, c, Syntax::Markdown), blank_label, &blank_cols);
        assert_eq!(blank_cleaned, "See `Foo` here.");
        assert_eq!(blank_out_cols.len(), blank_cleaned.len());
    }

    mod scaladoc_tests {
        use crate::extract::comments::doc_formats::doxygen::fixtures::{
            TestResult, block, classified_of, prose_of, tags,
        };
        use crate::extract::text::Tags;

        fn check(lines: &[&str], expected: &[&str]) -> TestResult {
            let text = block("/**", lines) + "def f(): Int = 1\n";
            assert_eq!(prose_of("A.scala", &text, &Tags::default())?, expected, "{lines:?}");
            Ok(())
        }

        #[test]
        fn the_head_of_each_block_tag_is_not_prose_and_the_description_is() -> TestResult {
            let heads = [
                ("@param maxAge ", "The age."),
                ("@tparam T ", "The type."),
                ("@throws IllegalStateException ", "If the map is closed."),
                ("@groupdesc Ops ", "The operations."),
                ("@return ", "The count of rows."),
                ("@note ", "Careful here."),
                ("@example ", "Use it like this."),
                ("@todo ", "Read the header too."),
                ("@deprecated ", "Use the new reader."),
                ("@constructor ", "Makes the map."),
                ("@shortDescription ", "The map."),
            ];
            for (head, description) in heads {
                check(&["Does a thing.", "", &format!("{head}{description}")], &["Does a thing.", description])?;
            }
            Ok(())
        }

        #[test]
        fn a_name_a_version_or_a_reference_is_markup_in_every_format() -> TestResult {
            // ADR 22 of Tersely, not Scaladoc: `MarkupConversion.parse` in `Comments.scala` renders these as text.
            for line in ["@since 2.12", "@version 2", "@author A Person", "@see [[Other]] to do it instead."] {
                check(&["Does a thing.", "", line], &["Does a thing."])?;
            }
            Ok(())
        }

        #[test]
        fn a_block_tag_of_an_identifier_a_number_or_a_label_is_markup() -> TestResult {
            let lines = [
                // `group` is `markupToString`, and `groupprio` is `toInt`.
                "@group Ops",
                "@groupname Ops Operations",
                "@groupprio Ops 100",
                "@hideImplicitConversion convert",
                // `removeSections` in `dotc/core/Comments.scala` takes these out of the body.
                "@define coll collection",
                "@usecase def f(): Int",
                // `Preparser.preparse` reads no other tag into the comment.
                "@inheritanceDiagram hideDiagram",
                "@contentDiagram hideNodes",
                "@template",
                "@syntax wiki",
                "@unknown value",
            ];
            for line in lines {
                check(&["Does a thing.", "", line], &["Does a thing."])?;
            }
            Ok(())
        }

        #[test]
        fn the_text_of_a_tag_continues_on_the_next_lines() -> TestResult {
            check(
                &["@param key the key that the map reads,", "        wrapped over", "        three lines."],
                &["the key that the map reads,\nwrapped over\nthree lines."],
            )
        }

        #[test]
        fn a_link_a_variable_and_an_inline_tag_are_code_or_text() -> TestResult {
            let cases = [
                ("Reads [[scala.Option]] twice.", "Reads `scala.Option` twice."),
                ("Reads [[Option the option]] twice.", "Reads the option twice."),
                ("Reads [[Option#get]] twice.", "Reads `Option#get` twice."),
                ("Reads the $coll twice.", "Reads the `coll` twice."),
                ("Reads the ${coll} twice.", "Reads the `coll` twice."),
                ("Reads the \\$coll twice.", "Reads the \\$coll twice."),
                ("Reads `[[Option]]` twice.", "Reads `[[Option]]` twice."),
                ("Reads {@link Option} twice.", "Reads `Option` twice."),
                ("Reads {@code key} twice.", "Reads `key` twice."),
                ("Reads {@link Option the option} twice.", "Reads the option twice."),
                ("Reads <b>two</b> <code>rows</code> <a href=\"x.html\">here</a>.", "Reads two `rows` here."),
            ];
            for (line, expected) in cases {
                check(&[line], &[expected])?;
            }
            Ok(())
        }

        #[test]
        fn the_code_of_both_syntaxes_is_code() -> TestResult {
            // `CodeBlockStartRegex` in `Regexes.scala` and `WikiCodeBlockParser` start `{{{`.
            // Flexmark reads the rest.
            let blocks: [&[&str]; 6] = [
                &["{{{", "val x = 1", "@param x in code", "}}}"],
                &["{{{ val x = 1 }}}"],
                &["```scala", "val x = 1", "```"],
                &["<pre>", "val x = 1", "</pre>"],
                &["      val x = 1", "      val y = 2"],
                &["{@code", "  val x = 1", "}"],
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
        fn four_blanks_in_a_comment_line_are_no_code_after_the_cleaner() -> TestResult {
            // The star and one blank lead each line.
            // `CleanCommentLine` removes a second blank, and three blanks stay.
            check(&["Does a thing.", "", "    val x = 1"], &["Does a thing.\n\n   val x = 1"])
        }

        #[test]
        fn a_title_of_the_wiki_syntax_is_text_in_markdown() -> TestResult {
            // `MarkdownParser.parseToMarkdown` has no rule for `= Title =`, so flexmark reads a paragraph.
            check(&["Does a thing.", "", "= Usage =", "More."], &["Does a thing.\n\n= Usage =\nMore."])
        }

        #[test]
        fn a_tag_starts_before_the_markdown_parser_reads_the_line() -> TestResult {
            // `Preparser.preparse` matches `SymbolTagRegex` at any indent, before flexmark reads any code.
            check(&["Does a thing.", "", "        @param x the value."], &["Does a thing.", "the value."])?;
            // `inCodeBlock` of `Preparser.preparse` stops the tags in a fence.
            check(&["Does a thing.", "", "```", "@param x the value.", "```"], &["Does a thing."])
        }

        #[test]
        fn the_empty_lines_of_a_tag_are_gone_before_the_markdown_parser() -> TestResult {
            // `Preparser.preparse` drops an empty line that follows a tag, so a later line continues the tag.
            check(&["@note First.", "", "      Second."], &["First.\n\nSecond."])
        }

        #[test]
        fn a_link_definition_is_markup() -> TestResult {
            check(
                &["Does a thing.", "", "[a]: http://example.com/a", "", "Then more."],
                &["Does a thing.", "Then more."],
            )
        }

        #[test]
        fn the_indent_that_the_stars_leave_means_nothing() -> TestResult {
            let text =
                "/** Does a thing.\n *\n *  More text,\n *  and more.\n *\n *  @param x the value.\n */\ndef f() = 1\n";
            assert_eq!(
                prose_of("A.scala", text, &Tags::default())?,
                ["Does a thing.\n\nMore text,\nand more.", "the value."]
            );
            Ok(())
        }

        #[test]
        fn an_indented_list_is_prose() -> TestResult {
            let lines = ["Does a thing:", "  - The first item,", "    continued here.", "  - The second item."];
            let text = block("/**", &lines) + "def f() = 1\n";
            assert!(classified_of("A.scala", &text, &Tags::default())?.not_prose.is_empty());
            assert_eq!(
                prose_of("A.scala", &text, &Tags::default())?,
                ["Does a thing:\n - The first item,\n   continued here.\n - The second item."]
            );
            Ok(())
        }

        #[test]
        fn the_html_that_holds_no_text_is_markup() -> TestResult {
            check(
                &["Does a thing.", "<p>", "More text.", "<ul>", "<li>One.", "</ul>", "Last."],
                &["Does a thing.", "More text.", "One.", "Last."],
            )
        }

        #[test]
        fn a_tag_of_the_project_applies_in_a_doc_comment() -> TestResult {
            let text = "/**\n * Does a thing.\n * @contract the thing that the code\n * holds.\n */\ndef f() = 1\n";
            let config = tags(&[], &["contract"]);
            assert_eq!(prose_of("A.scala", text, &config)?, ["Does a thing.", "the thing that the code\nholds."]);
            Ok(())
        }

        #[test]
        fn the_other_comments_of_scala_have_no_tags() -> TestResult {
            let text = "// @param x the value\ndef f() = 1\n";
            assert_eq!(prose_of("A.scala", text, &Tags::default())?, ["@param x the value"]);
            Ok(())
        }
    }

    mod wiki_tests {
        use std::collections::BTreeSet;

        use crate::extract::comments::classify::{classify, mark_code, own_code_lines};
        use crate::extract::comments::doc_formats::doxygen::fixtures::{TestResult, block};
        use crate::extract::comments::doc_formats::{DocStyle, ScaladocStyle};
        use crate::extract::comments::extract::{comments_of, language_of};
        use crate::extract::text::Tags;

        fn prose(lines: &[&str]) -> TestResult<Vec<String>> {
            let text = block("/**", lines) + "def f(): Int = 1\n";
            let mut comments = comments_of("A.scala", &text).ok_or("no comments")?;
            let source: Vec<String> = text.lines().map(str::to_string).collect();
            let language = language_of("A.scala");
            let style = DocStyle { scaladoc: ScaladocStyle::Wiki, ..DocStyle::default() };
            let own = own_code_lines(&source, &comments, language, style);
            mark_code(&mut comments, &own);
            let found = classify(&source, &comments, &BTreeSet::new(), &Tags::default(), language, style);
            Ok(found.segments.iter().map(|segment| segment.text().trim().to_string()).collect())
        }

        #[test]
        fn a_title_is_a_heading() -> TestResult {
            // `WikiParser.block` in `CommentFactoryBase.scala` of Scala 2 reads a line that starts with `=` as a title.
            assert_eq!(
                prose(&["Does a thing.", "", "= Usage =", "More.", "", "==Details==", "Last."])?,
                ["Does a thing.\n\n# Usage\nMore.\n\n## Details\nLast."]
            );
            Ok(())
        }

        #[test]
        fn markdown_code_is_text_and_the_wiki_code_is_code() -> TestResult {
            // The wiki has no fence and no indented code, and `WikiParser.code` reads `{{{`.
            assert_eq!(
                prose(&["Does a thing.", "", "{{{", "val x = 1", "}}}", "", "    not code", "", "Then more."])?,
                ["Does a thing.", "not code\n\nThen more."]
            );
            assert_eq!(prose(&["Does a thing.", "", "```scala", "x", "```"])?, ["Does a thing.\n\n```scala\nx\n```"]);
            Ok(())
        }

        #[test]
        fn a_rule_is_markup() -> TestResult {
            // `WikiParser.hrule` reads `----`.
            assert_eq!(prose(&["Does a thing.", "----", "More."])?, ["Does a thing.", "More."]);
            Ok(())
        }

        #[test]
        fn the_inline_markup_of_the_wiki_is_no_text() -> TestResult {
            assert_eq!(
                prose(&["Does '''bold''' and ''it'' and __under__ and ,,sub,, and ^sup^ and `__code__`."])?,
                ["Does bold and it and under and sub and sup and `__code__`."]
            );
            Ok(())
        }

        #[test]
        fn one_blank_after_the_star_goes_and_the_tags_are_the_same() -> TestResult {
            // `CleanCommentLine` in `CommentFactoryBase.scala` has `\*\s?`.
            assert_eq!(prose(&["Does a thing.", "@since 2.12", "@group Ops"])?, ["Does a thing."]);
            Ok(())
        }
    }
}
