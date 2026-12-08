// SPDX-License-Identifier: MIT
//! Reader for Scaladoc comments (`/** */`).

use std::sync::OnceLock;

use fancy_regex::{Captures as FancyCaptures, Regex as FancyRegex};
use regex::Regex;

use crate::comments::doc_formats::commonmark::{MarkdownCode, indent_of, unindent};
use crate::comments::doc_formats::inline::{
    Closer, Edit, Line, Scanner, apply_spans, decide_tag, outside_spans, outside_spans_plain,
};
use crate::comments::doc_formats::{DocFormat, DocStyle, Role, Row, javadoc};
use crate::comments::extract::Language;
use crate::text::{DocTag, Tags, match_tag};

fn prose_tag_words(name: &str) -> Option<usize> {
    match name {
        "param" | "tparam" | "throws" | "groupdesc" => Some(1),
        "see" | "return" | "note" | "example" | "todo" | "deprecated" | "constructor" | "shortDescription" => Some(0),
        _ => None,
    }
}

fn opener_re() -> &'static FancyRegex {
    static RE: OnceLock<FancyRegex> = OnceLock::new();
    RE.get_or_init(|| {
        crate::compile_fancy_regex(r"(?i:(?P<wiki>\{\{\{)|(?P<pre><pre\b[^>]*>)|\{@(?:code|literal)(?![A-Za-z]))")
    })
}

fn end_wiki_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"\}\}\}"))
}

fn title_re() -> &'static FancyRegex {
    static RE: OnceLock<FancyRegex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_fancy_regex(r"\A\s*(={1,6})\s*(?P<text>[^\s=].*?)\s*\1\s*\z"))
}

fn link_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"\[\[(?P<name>[^\s\[\]]+)(?:\s+(?P<text>[^\[\]]*?))?\s*\]\]"))
}

fn variable_re() -> &'static FancyRegex {
    static RE: OnceLock<FancyRegex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_fancy_regex(r"(?<!\\)\$(?:\{(?P<braced>[A-Za-z_]\w*)\}|(?P<bare>[A-Za-z_]\w*))"))
}

fn closer_of(found: &FancyCaptures<'_, str>) -> Closer {
    if found.name("wiki").is_some() {
        Closer::Plain(end_wiki_re())
    } else if found.name("pre").is_some() {
        Closer::Plain(javadoc::end_pre_re())
    } else {
        Closer::Braces { depth: 1 }
    }
}

/// Classifies each row of a Scaladoc comment as prose, markup, or code.
pub(crate) fn read_scaladoc(rows: &mut [Row], tags: &Tags) {
    if let Some(rest) = rows.get_mut(1..) {
        unindent(rest);
    }
    let mut markdown = MarkdownCode::new(Some(tags), false, 4, Some(0));
    let mut scanner = Scanner::new(opener_re(), |found| Some(closer_of(found)));
    for row in rows.iter_mut() {
        if row.role.is_some() {
            continue;
        }
        if (row.blank() || !scanner.is_open()) && markdown.reads(row, true) {
            row.role = Some(Role::Code);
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
        } else if let Some(title) = title_re().captures(row.text.as_str()).ok().flatten()
            && let (Some(eq), Some(text_match)) = (title.get(1), title.name("text"))
        {
            read_title(row, eq.as_str().len(), text_match.start(), text_match.end());
        } else if javadoc::is_table_start(&row.text)
            || javadoc::is_heading_start(&row.text)
            || javadoc::is_only_html(&row.text)
        {
            row.decide(Role::Markup, 0, false, false);
        } else if let Some(block_end) = javadoc::block_match_end(&row.text) {
            row.decide(Role::Prose, block_end, true, false);
        } else if indent_of(&row.text) > 0 {
            row.role = Some(Role::Prose);
        }
    }
}

fn read_tag(row: &mut Row, name: &str, end: usize, tags: &Tags) {
    if tags.contains(name) {
        return;
    }
    decide_tag(row, end, prose_tag_words(name));
}

fn read_title(row: &mut Row, eq_len: usize, text_start: usize, text_end: usize) {
    let mut edit = Edit::new(&row.text, &row.columns);
    edit.put(&format!("{} ", "#".repeat(eq_len)), None);
    edit.drop(text_start);
    edit.keep(text_end);
    edit.drop(row.text.len());
    (row.text, row.columns) = edit.done();
    row.decide(Role::Prose, 0, false, false);
}

/// Removes inline tags, HTML markup, wiki links, and `@define` variables from prose.
pub(crate) fn clean_scaladoc(text: &str, columns: &[Option<usize>]) -> (String, Vec<Option<usize>>) {
    let mut line = Line::new(text, columns);
    javadoc::clean_javadoc_line(&mut line);
    line.pass(|text, columns, spans| {
        let found = outside_spans_plain(text, spans, link_re());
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
        Some(edit.done())
    });
    line.pass(|text, columns, spans| {
        let found = outside_spans(text, spans, variable_re());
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
        Some(edit.done())
    });
    line.into_owned()
}

/// Format reader for Scala Scaladoc comments.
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

    fn clean(&self, text: &mut String, columns: &mut Vec<Option<usize>>) {
        (*text, *columns) = clean_scaladoc(text, columns);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(number: usize, text: &str) -> Row {
        let cols = (0..text.chars().count()).map(Some).collect();
        Row::new(number, text.to_string(), cols, "/**".to_string())
    }

    #[test]
    fn classifies_scaladoc_wiki_blocks_titles_and_tags() {
        let tags = Tags::default();
        let mut rows = vec![
            row(1, "Does a thing."),
            row(2, "  ==Details=="),
            row(3, "  {{{"),
            row(4, "  val x = 1"),
            row(5, "  }}}"),
            row(6, "  Reads {{{x}}} twice."),
            row(7, "  @tparam T The type."),
            row(8, "  @define coll collection"),
            row(9, "  "),
            row(10, "      indented_code()"),
        ];
        read_scaladoc(&mut rows, &tags);

        assert_eq!(rows[0].role, None);
        assert_eq!(rows[1].role, Some(Role::Prose));
        assert_eq!(rows[1].text, "## Details");
        assert_eq!(rows[1].columns.len(), rows[1].text.chars().count());

        assert_eq!(rows[2].role, Some(Role::Code));
        assert_eq!(rows[3].role, Some(Role::Code));
        assert_eq!(rows[4].role, Some(Role::Code));
        assert_eq!(rows[5].text, "Reads `x` twice.");

        assert_eq!(rows[6].role, Some(Role::Prose));
        assert_eq!(&rows[6].text[rows[6].start..], "The type.");
        assert_eq!(rows[7].role, Some(Role::Markup));
        assert_eq!(rows[9].role, Some(Role::Code));
    }

    #[test]
    fn cleans_links_variables_and_unicode_columns() {
        let text = "Reads \u{03b1} [[scala.Option]], [[Option the option]], $coll, ${coll}, \\$coll, and `[[Keep]]`.";
        let cols: Vec<Option<usize>> = (0..text.chars().count()).map(Some).collect();
        let (cleaned, out_cols) = clean_scaladoc(text, &cols);
        assert_eq!(cleaned, "Reads \u{03b1} `scala.Option`, the option, `coll`, `coll`, \\$coll, and `[[Keep]]`.");
        assert_eq!(out_cols.len(), cleaned.chars().count());

        let blank_label = "See [[Foo   ]] here.";
        let blank_cols: Vec<Option<usize>> = (0..blank_label.chars().count()).map(Some).collect();
        let (blank_cleaned, blank_out_cols) = clean_scaladoc(blank_label, &blank_cols);
        assert_eq!(blank_cleaned, "See `Foo` here.");
        assert_eq!(blank_out_cols.len(), blank_cleaned.chars().count());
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
                &["the key that the map reads,\n        wrapped over\n        three lines."],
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
        fn code_is_code_in_both_syntaxes() -> TestResult {
            let blocks: [&[&str]; 6] = [
                &["{{{", "val x = 1", "@param x in code", "}}}"],
                &["{{{ val x = 1 }}}"],
                &["```scala", "val x = 1", "```"],
                &["<pre>", "val x = 1", "</pre>"],
                &["    val x = 1", "    val y = 2"],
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
        fn a_title_is_a_heading() -> TestResult {
            check(
                &["Does a thing.", "", "= Usage =", "More.", "", "==Details==", "Last."],
                &["Does a thing.\n\n# Usage\nMore.\n\n## Details\nLast."],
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
                ["Does a thing:\n  - The first item,\n    continued here.\n  - The second item."]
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
