// SPDX-License-Identifier: MIT
//! Reader for Dart doc comments (`///` and `/** */`).

use std::sync::OnceLock;

use fancy_regex::Regex as FancyRegex;
use regex::Regex;

use crate::comments::doc_formats::commonmark::read_commonmark;
use crate::comments::doc_formats::{DocFormat, DocStyle, Role, Row, byte_to_char_idx, splice};
use crate::comments::extract::Language;
use crate::text::Tags;

fn directive_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r" *(?:\{@[A-Za-z][\w-]*(?:\s[^}]*)?\}|@nodoc\b) *"))
}

fn reference_re() -> &'static FancyRegex {
    static RE: OnceLock<FancyRegex> = OnceLock::new();
    RE.get_or_init(|| {
        crate::compile_fancy_regex(r"(?<![\w\])])\[(?:(?:new|const) )?[A-Za-z_]\w*(?:\.[A-Za-z_]\w*)*\](?![\w(\[:])")
    })
}

fn body_start_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"\{@(?:tool|inject-html)\b"))
}

fn body_end_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"\{@end-(?:tool|inject-html)\}"))
}

/// Wraps each Dart code reference in backticks while keeping source column mappings aligned.
pub(crate) fn clean_dart(text: &str, columns: &[Option<usize>]) -> (String, Vec<Option<usize>>) {
    let mut chars: Vec<char> = text.chars().collect();
    for m in reference_re().find_iter(text).flatten() {
        let c_start = byte_to_char_idx(text, m.start());
        let c_end = byte_to_char_idx(text, m.end());
        if c_end > c_start {
            chars[c_start] = '`';
            chars[c_end - 1] = '`';
        }
    }
    (chars.into_iter().collect(), columns.to_vec())
}

/// Marks CommonMark code blocks, dartdoc directives, and `{@tool}` or `{@inject-html}` bodies.
pub(crate) fn read_dart(rows: &mut [Row], tags: &Tags) {
    let mut in_body = false;
    let mut visit = |row: &mut Row| {
        if in_body {
            in_body = !body_end_re().is_match(&row.text);
            row.role = Some(Role::Code);
            return;
        }
        let found: Vec<(usize, usize)> = directive_re().find_iter(&row.text).map(|m| (m.start(), m.end())).collect();
        if found.is_empty() {
            return;
        }
        in_body = body_start_re().is_match(&row.text) && !body_end_re().is_match(&row.text);
        if directive_re().replace_all(&row.text, "").trim().is_empty() {
            row.role = Some(Role::Markup);
        } else {
            let text_len = row.text.len();
            let edits: Vec<(usize, usize, String, Vec<Option<usize>>)> = found
                .into_iter()
                .map(|(start, end)| {
                    if start > 0 && end < text_len {
                        (start, end, " ".to_string(), vec![None])
                    } else {
                        (start, end, String::new(), Vec::new())
                    }
                })
                .collect();
            splice(row, &edits);
        }
    };
    read_commonmark(rows, tags, Some(&mut visit));
}

/// Format reader for Dart doc comments.
pub(crate) struct DartDoc;

impl DocFormat for DartDoc {
    fn languages(&self) -> &'static [Language] {
        &[Language::Dart]
    }

    fn markers(&self) -> &'static [&'static str] {
        &["///", "/**"]
    }

    fn read(&self, rows: &mut [Row], tags: &Tags, _style: DocStyle) {
        read_dart(rows, tags);
    }

    fn clean(&self, text: &str, columns: &[Option<usize>]) -> (String, Vec<Option<usize>>) {
        clean_dart(text, columns)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::comments::classify::NotProseReason;
    use crate::comments::doc_formats::testing::{TestResult, prose_of, read, reasons_of};
    use crate::document::Segment;

    fn row(number: usize, text: &str) -> Row {
        let cols = (0..text.chars().count()).map(Some).collect();
        Row::new(number, text.to_string(), cols, "///".to_string())
    }

    #[test]
    fn cleans_code_references_and_keeps_markdown_links() {
        let line = "Calls \u{03b1} [url], [Client.send], [new Foo.bar], and [site](https://dart.dev).";
        let cols: Vec<Option<usize>> = (0..line.chars().count()).map(Some).collect();
        let (cleaned, out_cols) = clean_dart(line, &cols);
        assert_eq!(cleaned, "Calls \u{03b1} `url`, `Client.send`, `new Foo.bar`, and [site](https://dart.dev).");
        assert_eq!(out_cols, cols);
    }

    #[test]
    fn marks_directives_inline_directives_and_tool_bodies() {
        let tags = Tags::default();
        let mut rows = vec![
            row(1, "Fetches \u{03b1} page. {@macro cached}"),
            row(2, "Before {@nodoc} after."),
            row(3, "{@template fetch}"),
            row(4, "{@tool snippet}"),
            row(5, "var x = 1;"),
            row(6, "{@end-tool}"),
            row(7, "End."),
        ];
        read_dart(&mut rows, &tags);
        assert_eq!(rows[0].text, "Fetches \u{03b1} page.");
        assert_eq!(rows[0].columns.len(), rows[0].text.chars().count());
        assert_eq!(rows[0].role, None);
        assert_eq!(rows[1].text, "Before after.");
        assert_eq!(rows[1].columns.len(), rows[1].text.chars().count());
        assert_eq!(rows[2].role, Some(Role::Markup));
        assert_eq!(rows[3].role, Some(Role::Markup));
        assert_eq!(rows[4].role, Some(Role::Code));
        assert_eq!(rows[5].role, Some(Role::Code));
        assert_eq!(rows[6].role, None);
    }

    #[test]
    fn marks_fenced_and_indented_code() {
        let tags = Tags::default();
        let mut rows = vec![row(1, "Intro."), row(2, ""), row(3, "```dart"), row(4, "print(1);"), row(5, "```")];
        read_dart(&mut rows, &tags);
        assert_eq!(rows[2].role, Some(Role::Code));
        assert_eq!(rows[3].role, Some(Role::Code));
        assert_eq!(rows[4].role, Some(Role::Code));
    }

    #[test]
    fn directives_are_markup_and_code_is_code() -> TestResult {
        let text = concat!(
            "/// Fetches a page by [url].\n///\n/// {@template fetch}\n/// The page is cached.\n",
            "/// {@endtemplate}\n///\n/// ```dart\n/// var x = 1;\n/// ```\n///\n/// {@macro fetch}\nvoid fetch() {}\n"
        );
        let classified = read("a.dart", text, &Tags::default())?;
        let segments: Vec<String> = classified.segments.iter().map(Segment::text).collect();
        assert_eq!(segments, ["Fetches a page by `url`.", "The page is cached."]);
        assert_eq!(
            classified.not_prose,
            BTreeMap::from([
                (3, NotProseReason::Markup),
                (5, NotProseReason::Markup),
                (7, NotProseReason::Code),
                (8, NotProseReason::Code),
                (9, NotProseReason::Code),
                (11, NotProseReason::Markup),
            ])
        );
        Ok(())
    }

    #[test]
    fn a_block_comment_is_read() -> TestResult {
        let text = "/**\n * Fetches a page by [url].\n *\n * ```\n * x();\n * ```\n */\nvoid fetch() {}\n";
        assert_eq!(prose_of("a.dart", text, &Tags::default())?, ["Fetches a page by `url`."]);
        assert_eq!(
            reasons_of("a.dart", text, &Tags::default())?,
            BTreeMap::from([(4, NotProseReason::Code), (5, NotProseReason::Code), (6, NotProseReason::Code)])
        );
        Ok(())
    }
}
