// SPDX-License-Identifier: MIT
//! Reader for Javadoc comments (`/** */`) and Java Markdown comments (`///`, JEP 467).

use std::sync::OnceLock;

use fancy_regex::{Captures as FancyCaptures, Regex as FancyRegex};
use regex::Regex;

use crate::comments::doc_formats::commonmark::{MarkdownCode, indent_of, unindent};
use crate::comments::doc_formats::inline::{
    Closer, Edit, Line, Scanner, apply_spans, close_brace, decide_tag, in_span, outside_spans, outside_spans_plain,
    skip_spaces,
};
use crate::comments::doc_formats::{DocFormat, DocStyle, Role, Row};
use crate::comments::extract::Language;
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

fn opener_re() -> &'static FancyRegex {
    static RE: OnceLock<FancyRegex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_fancy_regex(r"(?i:(?P<pre><pre\b[^>]*>)|\{@(?:code|literal|snippet)(?![A-Za-z]))"))
}

/// Returns the closing `</pre>` pattern shared with Scaladoc.
pub(crate) fn end_pre_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"(?i:</pre\s*>)"))
}

fn html_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(&format!(r"(?i:{TAG_OF_HTML})")))
}

fn block_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        crate::compile_regex(
            r"\A(?i:(?:</?(?:p|li|ul|ol|dl|dt|dd|table|tbody|thead|tfoot|tr|td|th|caption|div|blockquote|hr|br|h[1-6])\b[^<>]*>\s*)+)",
        )
    })
}

fn table_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"\A(?i:</?(?:table|caption|thead|tbody|tfoot|tr|td|th)\b)"))
}

fn heading_re() -> &'static FancyRegex {
    static RE: OnceLock<FancyRegex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_fancy_regex(r"\A(?i:<h([1-6])\b[^<>]*>.*</h\1>\s*)\z"))
}

fn only_html_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(&format!(r"\A(?i:(?:{TAG_OF_HTML}\s*)+)\z")))
}

fn inline_code_re() -> &'static FancyRegex {
    static RE: OnceLock<FancyRegex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_fancy_regex(r"(?i:<(code|tt)>([^<`]*)</\1>)"))
}

fn name_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"\A[A-Za-z]+"))
}

fn link_re() -> &'static FancyRegex {
    static RE: OnceLock<FancyRegex> = OnceLock::new();
    RE.get_or_init(|| {
        let identifier = r"[A-Za-z_$][\w$]*";
        let qualified = format!(r"{identifier}(?:\.{identifier})*");
        let member = format!(r"(?:#{identifier}(?:\((?:[^()\[\]\\]|\\[\[\]])*\))?)");
        let reference = format!(r"(?:{qualified}/(?:{qualified}{member}?|{member})?|{qualified}{member}?|{member})");
        let pattern =
            format!(r"(?<!\\)\[(?P<text>[^\[\]]+)\]\[{reference}\]|(?<!\\)\[(?P<name>{reference})\](?![(\[:])");
        crate::compile_fancy_regex(&pattern)
    })
}

/// Reports whether `text` opens with an HTML table tag.
pub(crate) fn is_table_start(text: &str) -> bool {
    table_re().is_match(text)
}

/// Reports whether `text` matches a single-line HTML heading element.
pub(crate) fn is_heading_start(text: &str) -> bool {
    heading_re().is_match(text).unwrap_or(false)
}

/// Reports whether trimmed `text` holds only HTML tags and whitespace.
pub(crate) fn is_only_html(text: &str) -> bool {
    only_html_re().is_match(text.trim())
}

/// Returns the byte offset after leading block HTML tags when `text` starts with one.
pub(crate) fn block_match_end(text: &str) -> Option<usize> {
    block_re().find(text).map(|m| m.end())
}

fn closer_of(found: &FancyCaptures<'_, str>) -> Closer {
    if found.name("pre").is_some() { Closer::Plain(end_pre_re()) } else { Closer::Braces { depth: 1 } }
}

/// Classifies each row of a `/** */` Javadoc comment as prose, markup, or code.
pub(crate) fn read_javadoc(rows: &mut [Row], tags: &Tags) {
    let mut scanner = Scanner::new(opener_re(), |found| Some(closer_of(found)));
    for row in rows.iter_mut() {
        if row.role.is_some() || row.blank() {
            continue;
        }
        let spans = scanner.split(&row.text);
        if !spans.is_empty() {
            apply_spans(row, &spans);
            if row.role.is_some() {
                continue;
            }
        }
        let lead = row.indent();
        row.trim_leading_chars(lead);
        if row.text.trim().is_empty() {
            continue;
        }
        if let Some(DocTag { sigil, name, end }) = match_tag(&row.text)
            && sigil == '@'
        {
            let name = name.to_string();
            read_tag(row, &name, end, tags);
        } else if is_table_start(&row.text) || is_heading_start(&row.text) || is_only_html(&row.text) {
            row.decide(Role::Markup, 0, false, false);
        } else if let Some(block_end) = block_match_end(&row.text) {
            row.decide(Role::Prose, block_end, true, false);
        }
    }
}

/// Classifies each row of a `///` Java Markdown comment as prose, markup, or code.
pub(crate) fn read_markdown_javadoc(rows: &mut [Row], tags: &Tags) {
    unindent(rows);
    let mut markdown = MarkdownCode::new(Some(tags), true, 4, Some(0));
    let mut scanner = Scanner::new(opener_re(), |found| Some(closer_of(found)));
    for row in rows.iter_mut() {
        if row.role.is_some() {
            continue;
        }
        if (row.blank() || !scanner.is_open())
            && let Some(kind) = markdown.step(row, true)
        {
            row.role = Some(kind);
            continue;
        }
        if row.blank() {
            continue;
        }
        let spans = scanner.split(&row.text);
        if !spans.is_empty() {
            apply_spans(row, &spans);
            if row.role.is_some() {
                markdown.settle(row);
                continue;
            }
        }
        if let Some(DocTag { sigil, name, end }) = match_tag(&row.text)
            && sigil == '@'
        {
            let name = name.to_string();
            read_tag(row, &name, end, tags);
        } else if is_only_html(&row.text) {
            row.decide(Role::Markup, 0, false, false);
        } else if indent_of(&row.text) > 0 {
            row.role = Some(Role::Prose);
        }
    }
}

fn read_tag(row: &mut Row, name: &str, end: usize, tags: &Tags) {
    if tags.contains(name) {
        return;
    }
    if name == "serial" && matches!(row.text[end..].trim(), "include" | "exclude") {
        row.decide(Role::Markup, 0, false, true);
    } else {
        decide_tag(row, end, prose_tag_words(name));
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

/// Removes inline Javadoc tags and HTML markup from prose while preserving source columns.
pub(crate) fn clean_javadoc(text: &str, columns: &[Option<usize>]) -> (String, Vec<Option<usize>>) {
    let mut line = Line::new(text, columns);
    clean_javadoc_line(&mut line);
    line.into_owned()
}

/// Runs the passes of `clean_javadoc` on `line`, so that Scaladoc and Java Markdown add their own passes.
pub(crate) fn clean_javadoc_line(line: &mut Line<'_>) {
    line.pass(|text, columns, spans| {
        if !text.contains("{@") {
            return None;
        }
        let mut edit = Edit::new(text, columns);
        walk_inline_tags(text, spans, &mut edit, 0, text.len());
        Some(edit.done())
    });
    line.pass(|text, columns, spans| {
        let found = outside_spans(text, spans, inline_code_re());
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
        Some(edit.done())
    });
    line.pass(|text, columns, spans| {
        let found = outside_spans_plain(text, spans, html_re());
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
        Some(edit.done())
    });
}

/// Removes inline Javadoc tags, HTML markup, and Markdown reference link brackets from prose.
pub(crate) fn clean_markdown_javadoc(text: &str, columns: &[Option<usize>]) -> (String, Vec<Option<usize>>) {
    let mut line = Line::new(text, columns);
    clean_javadoc_line(&mut line);
    line.pass(|text, columns, spans| {
        let found = outside_spans(text, spans, link_re());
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
        Some(edit.done())
    });
    line.into_owned()
}

fn walk_inline_tags(text: &str, spans: &[(usize, usize)], edit: &mut Edit<'_>, start: usize, end: usize) {
    let mut at = start;
    while let Some(rel) = text[at..end].find("{@") {
        let open_at = at + rel;
        let Some(name_match) = name_re().find(&text[open_at + 2..]) else {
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

/// Format reader for Java block Javadoc comments (`/** */`).
pub(crate) struct Javadoc;

impl DocFormat for Javadoc {
    fn languages(&self) -> &'static [Language] {
        &[Language::Java]
    }

    fn markers(&self) -> &'static [&'static str] {
        &["/**"]
    }

    fn read(&self, rows: &mut [Row], tags: &Tags, _style: DocStyle) {
        read_javadoc(rows, tags);
    }

    fn clean(&self, text: &mut String, columns: &mut Vec<Option<usize>>) {
        (*text, *columns) = clean_javadoc(text, columns);
    }
}

/// Format reader for Java Markdown doc comments (`///`, JEP 467).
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

    fn clean(&self, text: &mut String, columns: &mut Vec<Option<usize>>) {
        (*text, *columns) = clean_markdown_javadoc(text, columns);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(number: usize, text: &str, marker: &str) -> Row {
        let cols = (0..text.chars().count()).map(Some).collect();
        Row::new(number, text.to_string(), cols, marker.to_string())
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
        assert_eq!(rows[4].role, Some(Role::Markup));
        assert_eq!(rows[5].role, Some(Role::Code));
        assert_eq!(rows[6].role, Some(Role::Code));
        assert_eq!(rows[7].role, Some(Role::Code));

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
        let cols: Vec<Option<usize>> = (0..line.chars().count()).map(Some).collect();
        let mut rows = vec![Row::new(1, line.to_string(), cols, "/**".to_string())];
        read_javadoc(&mut rows, &tags);

        let (cleaned, out_cols) = clean_javadoc(&rows[0].text, &rows[0].columns);
        assert_eq!(cleaned, "Reads \u{03b1} the `map` and `\u{03b2}` here.");
        assert_eq!(out_cols.len(), cleaned.chars().count());

        let idx_line = "See {@index \"search term\" desc} and {@docRoot}/x and {@value #MAX}.";
        let idx_cols: Vec<Option<usize>> = (0..idx_line.chars().count()).map(Some).collect();
        let (idx_cleaned, idx_out_cols) = clean_javadoc(idx_line, &idx_cols);
        assert_eq!(idx_cleaned, "See \"search term\" and /x and `#MAX`.");
        assert_eq!(idx_out_cols.len(), idx_cleaned.chars().count());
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

        let (cleaned, out_cols) = clean_markdown_javadoc(&rows[0].text, &rows[0].columns);
        assert_eq!(cleaned, "Reads `Map#get(Object)` and the list.");
        assert_eq!(out_cols.len(), cleaned.chars().count());

        let escaped = r"Reads `[Map]`, \[Map\], [String#copyValueOf(char\[\])], and [a](https://example.org).";
        let esc_cols: Vec<Option<usize>> = (0..escaped.chars().count()).map(Some).collect();
        let (esc_cleaned, esc_out_cols) = clean_markdown_javadoc(escaped, &esc_cols);
        assert_eq!(
            esc_cleaned,
            r"Reads `[Map]`, \[Map\], `String#copyValueOf(char\[\])`, and [a](https://example.org)."
        );
        assert_eq!(esc_out_cols.len(), esc_cleaned.chars().count());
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
                ("Reads {@literal <T>} twice.", "Reads `<T>` twice."),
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
                ("Reads&nbsp;two &lt;rows&gt;.", "Reads&nbsp;two &lt;rows&gt;."),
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
                &["Does a thing.", "More text.", "One.", "Two.", "Last."],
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
