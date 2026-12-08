// SPDX-License-Identifier: MIT
//! This module reads Scaladoc comments (`/** */`).

use std::sync::LazyLock;

use fancy_regex::{Captures as FancyCaptures, Regex as FancyRegex};
use regex::Regex;

use crate::comments::doc_formats::cmark::{Tool, body_roles};
use crate::comments::doc_formats::commonmark::indent_of;
use crate::comments::doc_formats::inline::{
    Closer, Edit, Line, Scanner, decide_tag, outside_spans, outside_spans_plain, scan_row,
};
use crate::comments::doc_formats::{DocFormat, DocStyle, Edited, Role, Row, javadoc};
use crate::comments::extract::Language;
use crate::text::{DocTag, Tags, match_tag};

fn prose_tag_words(name: &str) -> Option<usize> {
    match name {
        "param" | "tparam" | "throws" | "groupdesc" => Some(1),
        "see" | "return" | "note" | "example" | "todo" | "deprecated" | "constructor" | "shortDescription" => Some(0),
        _ => None,
    }
}

static OPENER_RE: LazyLock<FancyRegex> = LazyLock::new(|| {
    crate::compile_fancy_regex(r"(?i:(?P<wiki>\{\{\{)|(?P<pre><pre\b[^>]*>)|\{@(?:code|literal)(?![A-Za-z]))")
});

static END_WIKI_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"\}\}\}"));

static LINK_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::compile_regex(r"\[\[(?P<name>[^\s\[\]]+)(?:\s+(?P<text>[^\[\]]*?))?\s*\]\]"));

static VARIABLE_RE: LazyLock<FancyRegex> =
    LazyLock::new(|| crate::compile_fancy_regex(r"(?<!\\)\$(?:\{(?P<braced>[A-Za-z_]\w*)\}|(?P<bare>[A-Za-z_]\w*))"));

fn closer_of(found: &FancyCaptures<'_, str>) -> Closer {
    if found.name("wiki").is_some() {
        Closer::Plain(&END_WIKI_RE)
    } else if found.name("pre").is_some() {
        Closer::Plain(&javadoc::END_PRE_RE)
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
    LazyLock::new(|| crate::compile_regex(r"\A\s*<(?P<close>/?)(?P<name>[A-Za-z][A-Za-z0-9]*)(?:\s[^>]*)?>"));

/// The state of a row after `Cleaner.cleanHtml` of Scala 3 Scaladoc has replaced the tags that start it.
struct Lead {
    /// The byte where the text that the tool keeps starts.
    start: usize,
    /// Whether `cleanHtml` wrote a line break for one of the tags.
    /// It writes one for `<p>`, `<div>`, `<h1>` to `<h6>`, and `<li>`.
    breaks: bool,
}

/// Replaces the tags at the start of `text` as `cleanHtml` in `Cleaner.scala` does.
/// A tag outside `SAFE_TAGS` leaves no text, and some of them write a line break.
fn lead_of(text: &str) -> Lead {
    let mut start = 0;
    let mut breaks = false;
    while let Some(found) = HTML_TAG_RE.captures(&text[start..]) {
        let (Some(whole), Some(name)) = (found.get(0), found.name("name")) else {
            break;
        };
        let name = name.as_str();
        let closing = !found["close"].is_empty();
        if SAFE_TAGS.contains(&name) {
            break;
        }
        let heading = name.len() == 2 && name.starts_with('h') && name.as_bytes()[1].is_ascii_digit();
        // `case "p" | "div"`, `"h1"` to `"h6"`, `"/h1"` to `"/h6"`, and `"li"` in `cleanHtml` write line breaks.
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

/// One part of a comment that Scala 3 Scaladoc parses as Markdown on its own.
/// `Preparser.preparse` splits the comment into the body before the first tag and one text for each tag.
#[derive(Default)]
struct Part {
    /// The index of each row of the part, and the line of that row that the Markdown parser reads.
    lines: Vec<(usize, String)>,
    /// Whether the part is the text of a tag.
    tag: bool,
}

/// Classifies each row of a Scaladoc comment as prose, markup, or code.
/// It follows Scala 3 Scaladoc with its default syntax, Markdown.
/// The steps are `Cleaner.clean`, `Preparser.preparse`, and the Markdown parser on the body and on each tag.
fn read_scaladoc(rows: &mut [Row], tags: &Tags) {
    // `CleanCommentLine` in `Regexes.scala` removes the star and up to two blanks after it.
    // The extractor removed one blank.
    for row in rows.iter_mut().skip(1) {
        if row.text.starts_with(char::is_whitespace) {
            let width = row.text.chars().next().map_or(0, char::len_utf8);
            row.trim_leading(width);
        }
    }
    let mut scanner = Scanner::new(&OPENER_RE, |found| Some(closer_of(found)));
    // `inCodeBlock` of `Preparser.preparse` holds while a run of backticks has opened a block.
    // No tag starts then.
    let mut fenced = false;
    let mut parts = vec![Part::default()];
    let mut in_tag = false;
    let mut heads = vec![false; rows.len()];
    for (index, row) in rows.iter_mut().enumerate() {
        let decided = row.role.is_some() || (!row.blank() && scan_row(&mut scanner, row));
        if decided {
            // A code block that the pre-parser keeps whole stands between the blocks of the Markdown text.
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
            fenced ^= has_fence(&row.text[head..]);
            continue;
        }
        let lead = lead_of(&row.text);
        let rest = row.text[lead.start..].to_string();
        if rest.trim().is_empty() && (lead.start > 0 || javadoc::is_only_html(&row.text)) {
            // A tag that `cleanHtml` drops leaves an empty line, which ends the paragraph.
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
        if has_fence(&rest) {
            fenced = !fenced;
        }
        if let Some(part) = parts.last_mut() {
            part.lines.push((index, rest));
        }
    }
    for part in &parts {
        read_part(rows, part, &heads);
    }
}

/// Gives the rows of one part the roles that the Markdown parser of Scala 3 Scaladoc gives them.
/// `MarkdownParser.parseToMarkdown` uses flexmark with the CommonMark profile, tables, task lists, and strikethrough.
fn read_part(rows: &mut [Row], part: &Part, heads: &[bool]) {
    let lines: Vec<Row> =
        part.lines.iter().map(|(index, text)| Row::new(rows[*index].number, text.clone(), Vec::new(), "/**")).collect();
    let roles = body_roles(&lines, Tool::Swift);
    for ((index, _), role) in part.lines.iter().zip(roles) {
        let row = &mut rows[*index];
        match role {
            Some(Role::Code) if heads[*index] => row.tag_code(),
            Some(Role::Code) => row.role = Some(Role::Code),
            Some(Role::Markup) if !heads[*index] => row.role = Some(Role::Markup),
            // `Preparser.preparse` appends the line to the text of the tag, so the tag continues after an empty line.
            _ if row.role.is_none() && part.tag && !heads[*index] && !row.blank() => row.tag_continuation(),
            _ if row.role.is_none() && !row.blank() && indent_of(&row.text) > 0 => row.prose(),
            _ => {}
        }
    }
}

/// Removes inline tags, HTML markup, wiki links, and `@define` variables from prose.
fn clean_scaladoc(text: &str, columns: &[Option<u32>]) -> Option<Edited> {
    let mut line = Line::new(text, columns);
    javadoc::clean_javadoc_line(&mut line);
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

pub(crate) struct Scaladoc;

impl DocFormat for Scaladoc {
    fn languages(&self) -> &'static [Language] {
        &[Language::Scala]
    }

    fn markers(&self) -> &'static [&'static str] {
        &["/**"]
    }

    fn read(&self, rows: &mut [Row], tags: &Tags, _style: DocStyle) {
        read_scaladoc(rows, tags);
    }

    fn clean(&self, text: &str, columns: &[Option<u32>]) -> Option<Edited> {
        clean_scaladoc(text, columns)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::comments::doc_formats::testing::applied;
    use crate::document::places_of;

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
        read_scaladoc(&mut rows, &tags);

        assert_eq!(rows[0].role, None);
        // `CleanCommentLine` in `Regexes.scala` of Scala 3 Scaladoc removes a second blank after the star.
        assert_eq!(rows[1].text, " Details");

        assert_eq!(rows[2].role, Some(Role::Code));
        assert_eq!(rows[3].role, Some(Role::Code));
        assert_eq!(rows[4].role, Some(Role::Code));
        assert_eq!(rows[5].text, " Reads `x` twice.");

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
        let (cleaned, out_cols) = applied(clean_scaladoc, text, &cols);
        assert_eq!(cleaned, "Reads \u{03b1} `scala.Option`, the option, `coll`, `coll`, \\$coll, and `[[Keep]]`.");
        assert_eq!(out_cols.len(), cleaned.len());

        let blank_label = "See [[Foo   ]] here.";
        let blank_cols = places_of(blank_label, 0);
        let (blank_cleaned, blank_out_cols) = applied(clean_scaladoc, blank_label, &blank_cols);
        assert_eq!(blank_cleaned, "See `Foo` here.");
        assert_eq!(blank_out_cols.len(), blank_cleaned.len());
    }

    mod scaladoc_tests {
        use crate::comments::doc_formats::doxygen::fixtures::{TestResult, block, classified_of, prose_of, tags};
        use crate::text::Tags;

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
                ("@see ", "`Other` to do it instead."),
            ];
            for (head, description) in heads {
                check(&["Does a thing.", "", &format!("{head}{description}")], &["Does a thing.", description])?;
            }
            check(
                &["Does a thing.", "", "@see [[Other]] to do it instead."],
                &["Does a thing.", "`Other` to do it instead."],
            )
        }

        #[test]
        fn a_block_tag_with_no_description_is_not_prose() -> TestResult {
            let lines = [
                "@since 2.12",
                "@version 2",
                "@author A Person",
                "@group Ops",
                "@groupname Ops Operations",
                "@groupprio Ops 100",
                "@define coll collection",
                "@usecase def f(): Int",
                "@inheritanceDiagram hideDiagram",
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
                &["the key that the map reads,\n       wrapped over\n       three lines."],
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
            check(&["@note First.", "", "      Second."], &["First.\n\n     Second."])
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
}
