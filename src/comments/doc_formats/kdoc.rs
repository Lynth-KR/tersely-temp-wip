// SPDX-License-Identifier: MIT
//! Reader for KDoc comments in Kotlin (`/** */`).

use std::sync::OnceLock;

use fancy_regex::Regex as FancyRegex;

use crate::comments::doc_formats::commonmark::MarkdownCode;
use crate::comments::doc_formats::inline::{Edit, head_end, outside_spans};
use crate::comments::doc_formats::{DocFormat, DocStyle, Role, Row};
use crate::comments::extract::Language;
use crate::text::{Tags, match_tag};

fn prose_tag_words(name: &str) -> Option<usize> {
    match name {
        "param" | "property" | "throws" | "exception" | "see" => Some(1),
        "return" | "constructor" | "receiver" => Some(0),
        _ => None,
    }
}

fn link_re() -> &'static FancyRegex {
    static RE: OnceLock<FancyRegex> = OnceLock::new();
    RE.get_or_init(|| {
        crate::compile_fancy_regex(r"\[(?P<text>[^\[\]]+)\]\[[^\[\]]*\]|\[(?P<name>[A-Za-z_][\w.]*)\](?![(\[:])")
    })
}

/// Marks Markdown code blocks and KDoc block tags across `rows`.
pub(crate) fn read_kdoc(rows: &mut [Row], tags: &Tags) {
    let mut markdown = MarkdownCode::plain();
    for row in rows.iter_mut() {
        if row.role.is_some() {
            continue;
        }
        if markdown.reads(row, true) {
            row.role = Some(Role::Code);
            continue;
        }
        if row.blank() {
            continue;
        }
        let Some((sigil, name, found_end)) = match_tag(&row.text) else {
            continue;
        };
        if sigil != '@' || tags.line.contains(&name) || tags.paragraph.contains(&name) {
            continue;
        }
        let Some(base_words) = prose_tag_words(&name) else {
            row.decide(Role::Markup, 0, false, true);
            continue;
        };
        let has_bracket = row.text[..found_end].ends_with(']');
        let words = if has_bracket { 0 } else { base_words };
        let start = head_end(&row.text, found_end, words);
        row.decide(Role::Prose, start, true, true);
    }
}

/// Converts KDoc bracket links outside backtick spans into prose text or inline code.
pub(crate) fn clean_kdoc(text: &str, columns: &[Option<usize>]) -> (String, Vec<Option<usize>>) {
    let mut edit = Edit::new(text, columns);
    for caps in outside_spans(text, link_re()) {
        let Some(full) = caps.get(0) else {
            continue;
        };
        edit.keep(full.start());
        if let Some(name) = caps.name("name") {
            edit.code(name.start(), name.end(), full.end());
        } else if let Some(link_text) = caps.name("text") {
            edit.drop(link_text.start());
            edit.keep(link_text.end());
            edit.drop(full.end());
        }
    }
    edit.done()
}

/// Format reader for Kotlin KDoc comments.
pub(crate) struct KDoc;

impl DocFormat for KDoc {
    fn languages(&self) -> &'static [Language] {
        &[Language::Kotlin]
    }

    fn markers(&self) -> &'static [&'static str] {
        &["/**"]
    }

    fn read(&self, rows: &mut [Row], tags: &Tags, _style: DocStyle) {
        read_kdoc(rows, tags);
    }

    fn clean(&self, text: &str, columns: &[Option<usize>]) -> (String, Vec<Option<usize>>) {
        clean_kdoc(text, columns)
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
    fn classifies_kdoc_tags_and_markdown_code() {
        let tags = Tags::default();
        let mut rows = vec![
            row(1, "Does a thing."),
            row(2, ""),
            row(3, "@param \u{03b1} The value."),
            row(4, "@param[name] The named value."),
            row(5, "@return The count."),
            row(6, "@sample samples.read"),
            row(7, "```kotlin"),
            row(8, "val x = 1"),
            row(9, "```"),
        ];
        read_kdoc(&mut rows, &tags);

        assert_eq!(rows[0].role, None);
        assert_eq!(rows[2].role, Some(Role::Prose));
        assert_eq!(&rows[2].text[rows[2].start..], "The value.");
        assert!(rows[2].begin);
        assert!(rows[2].tagged);

        assert_eq!(rows[3].role, Some(Role::Prose));
        assert_eq!(&rows[3].text[rows[3].start..], "The named value.");

        assert_eq!(rows[4].role, Some(Role::Prose));
        assert_eq!(&rows[4].text[rows[4].start..], "The count.");

        assert_eq!(rows[5].role, Some(Role::Markup));
        assert_eq!(rows[6].role, Some(Role::Code));
        assert_eq!(rows[7].role, Some(Role::Code));
        assert_eq!(rows[8].role, Some(Role::Code));
    }

    #[test]
    fn cleans_kdoc_links_and_keeps_unicode_columns() {
        let line = "Reads \u{03b1} [Reader.read], [the reader][Reader], `[Keep]`, and [page](https://example.org).";
        let cols: Vec<Option<usize>> = (0..line.chars().count()).map(Some).collect();
        let (cleaned, out_cols) = clean_kdoc(line, &cols);
        assert_eq!(cleaned, "Reads \u{03b1} `Reader.read`, the reader, `[Keep]`, and [page](https://example.org).");
        assert_eq!(out_cols.len(), cleaned.chars().count());
    }

    #[test]
    fn leaves_project_tags_to_comment_layer() {
        let mut tags = Tags::default();
        tags.paragraph.insert("contract".to_string());
        let mut rows = vec![row(1, "@contract Holds always.")];
        read_kdoc(&mut rows, &tags);
        assert_eq!(rows[0].role, None);
    }

    mod kdoc_tests {
        use crate::comments::doc_formats::doxygen::fixtures::{TestResult, block, prose_of, tags};
        use crate::text::Tags;

        fn check_in(name: &str, lines: &[&str], expected: &[&str]) -> TestResult {
            let text = block("/**", lines) + "fun f() {}\n";
            assert_eq!(prose_of(name, &text, &Tags::default())?, expected, "{name} {lines:?}");
            Ok(())
        }

        fn check(lines: &[&str], expected: &[&str]) -> TestResult {
            check_in("a.kt", lines, expected)
        }

        #[test]
        fn the_head_of_each_block_tag_is_not_prose_and_the_description_is() -> TestResult {
            let heads = [
                ("@param name ", "The name."),
                ("@param[name] ", "The name."),
                ("@property size ", "The size."),
                ("@return ", "The count of rows."),
                ("@return[label] ", "The count of rows."),
                ("@throws IOException ", "If the read fails."),
                ("@exception IOException ", "If the read fails."),
                ("@see Other ", "The other thing."),
                ("@constructor ", "Creates the reader."),
                ("@receiver ", "The reader."),
            ];
            for name in ["a.kt", "a.kts"] {
                for (head, description) in heads {
                    check_in(
                        name,
                        &["Does a thing.", "", &format!("{head}{description}")],
                        &["Does a thing.", description],
                    )?;
                }
            }
            Ok(())
        }

        #[test]
        fn a_block_tag_with_no_description_is_not_prose() -> TestResult {
            let lines = [
                "@sample samples.reader.read",
                "@see Other",
                "@author A Person",
                "@since 1.2",
                "@suppress",
                "@unknown value",
            ];
            for line in lines {
                check(&["Does a thing.", "", line], &["Does a thing."])?;
            }
            Ok(())
        }

        #[test]
        fn a_link_is_code_or_a_text() -> TestResult {
            let cases = [
                ("Reads the [Reader] twice.", "Reads the `Reader` twice."),
                ("Reads the [Reader.read] twice.", "Reads the `Reader.read` twice."),
                ("Reads the [the reader][Reader] twice.", "Reads the the reader twice."),
                (
                    "Reads the [page](https://example.org/page) twice.",
                    "Reads the [page](https://example.org/page) twice.",
                ),
                ("Reads the `[Reader]` twice.", "Reads the `[Reader]` twice."),
            ];
            for (line, expected) in cases {
                check(&[line], &[expected])?;
            }
            Ok(())
        }

        #[test]
        fn markdown_code_is_code() -> TestResult {
            let blocks = [("```kotlin", "val x = 1", "```"), ("~~~", "val x = 1", "~~~"), ("", "    val x = 1", "")];
            for (opener, content, closer) in blocks {
                check(
                    &["Does a thing.", "", opener, content, closer, "", "Then more."],
                    &["Does a thing.", "Then more."],
                )?;
            }
            check(&["Does a thing.", "", "$ run the tool"], &["Does a thing.\n\n$ run the tool"])
        }

        #[test]
        fn the_indent_of_a_tag_text_is_no_code() -> TestResult {
            check(
                &["@param name the name that", "        the function reads."],
                &["the name that\n        the function reads."],
            )
        }

        #[test]
        fn a_tag_of_the_project_applies_in_a_doc_comment() -> TestResult {
            let text = "/**\n * Does a thing.\n * @contract the thing that the code\n * holds.\n */\nfun f() {}\n";
            let config = tags(&[], &["contract"]);
            assert_eq!(prose_of("a.kt", text, &config)?, ["Does a thing.", "the thing that the code\nholds."]);
            assert_eq!(prose_of("a.kt", text, &Tags::default())?, ["Does a thing.", "holds."]);
            Ok(())
        }

        #[test]
        fn the_other_comments_of_kotlin_have_no_tags() -> TestResult {
            let text = "// @param x the value\nfun f() {}\n";
            assert_eq!(prose_of("a.kt", text, &Tags::default())?, ["@param x the value"]);
            Ok(())
        }
    }
}
