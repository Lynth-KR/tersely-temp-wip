// SPDX-License-Identifier: MIT AND BSD-3-Clause
//! This module reads Dart doc comments (`///` and `/** */`).

use std::sync::LazyLock;

use fancy_regex::Regex as FancyRegex;
use regex::Regex;

use crate::extract::comments::doc_formats::cmark::{Tool, read_body};
use crate::extract::comments::doc_formats::inline::{Edit, backtick_ends};
use crate::extract::comments::doc_formats::{DocFormat, DocStyle, Edited, Role, Row};
use crate::extract::comments::extract::Language;
use crate::extract::text::Tags;

static DIRECTIVE_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::extract::compile_regex(r" *(?:\{@[A-Za-z][\w-]*(?:\s[^}]*)?\}|@nodoc\b) *"));

static REFERENCE_RE: LazyLock<FancyRegex> = LazyLock::new(|| {
    crate::extract::compile_fancy_regex(
        r"(?<![\w\])])\[(?:(?:new|const) )?[A-Za-z_]\w*(?:\.[A-Za-z_]\w*)*\](?![\w(\[:])",
    )
});

/// The `{@tool}` and `{@inject-html}` blocks of `documentation_comment.dart` of dartdoc start and end at these.
pub(crate) static BODY_START_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::extract::compile_regex(r"\{@(?:tool|inject-html)\b"));

pub(crate) static BODY_END_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::extract::compile_regex(r"\{@end-(?:tool|inject-html)\}"));

/// Matches a row that holds a `{@template}` or `{@endtemplate}` directive alone, which dartdoc strips from the text.
pub(crate) static TEMPLATE_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::extract::compile_regex(r"\A\s*\{@(?:template\b[^}]*|endtemplate)\}\s*\z"));

/// Wraps each Dart code reference in backticks while keeping source column mappings aligned.
fn clean_dart(text: &str, columns: &[Option<u32>]) -> Option<Edited> {
    backtick_ends(text, columns, REFERENCE_RE.find_iter(text).flatten().map(|m| (m.start(), m.end())))
}

/// Marks CommonMark code blocks, dartdoc directives, and `{@tool}` or `{@inject-html}` bodies.
fn read_dart(rows: &mut [Row]) {
    let mut in_body = false;
    let visit = |row: &mut Row| {
        if in_body {
            in_body = !BODY_END_RE.is_match(&row.text);
            row.role = Some(Role::Code);
            return;
        }
        let found: Vec<(usize, usize)> = DIRECTIVE_RE.find_iter(&row.text).map(|m| (m.start(), m.end())).collect();
        if found.is_empty() {
            return;
        }
        in_body = BODY_START_RE.is_match(&row.text) && !BODY_END_RE.is_match(&row.text);
        if DIRECTIVE_RE.replace_all(&row.text, "").trim().is_empty() {
            row.role = Some(Role::Markup);
        } else {
            let mut edit = Edit::new(&row.text, &row.columns);
            for (start, end) in found {
                edit.keep(start);
                if start > 0 && end < row.text.len() {
                    edit.put(" ", None);
                }
                edit.drop(end);
            }
            if let Some((text, columns)) = edit.done() {
                row.text = text;
                row.columns = columns;
            }
        }
    };
    read_body(rows, Tool::Dartdoc, visit);
}

pub(crate) struct DartDoc;

impl DocFormat for DartDoc {
    fn languages(&self) -> &'static [Language] {
        &[Language::Dart]
    }

    fn markers(&self) -> &'static [&'static str] {
        &["///", "/**"]
    }

    fn read(&self, rows: &mut [Row], _tags: &Tags, _style: DocStyle) {
        read_dart(rows);
    }

    fn clean(&self, text: &str, columns: &[Option<u32>]) -> Option<Edited> {
        clean_dart(text, columns)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::extract::comments::classify::NotProseReason;
    use crate::extract::comments::doc_formats::testing::applied;
    use crate::extract::comments::doc_formats::testing::{TestResult, prose_of, read, reasons_of};
    use crate::extract::document::Segment;
    use crate::extract::document::places_of;

    fn row(number: usize, text: &str) -> Row {
        let cols = places_of(text, 0);
        Row::new(number, text.to_string(), cols, "///")
    }

    #[test]
    fn clean_dart_keeps_the_columns_of_unicode_text() {
        let text = "See \u{03b1} [x] end.";
        let cols = places_of(text, 0);
        let (coded, kept_cols) = applied(clean_dart, text, &cols);
        assert_eq!(coded, "See \u{03b1} `x` end.");
        assert_eq!(kept_cols, cols);
    }

    #[test]
    fn cleans_code_references_and_keeps_markdown_links() {
        let line = "Calls \u{03b1} [url], [Client.send], [new Foo.bar], and [site](https://dart.dev).";
        let cols = places_of(line, 0);
        let (cleaned, out_cols) = applied(clean_dart, line, &cols);
        assert_eq!(cleaned, "Calls \u{03b1} `url`, `Client.send`, `new Foo.bar`, and [site](https://dart.dev).");
        assert_eq!(out_cols, cols);
    }

    #[test]
    fn marks_directives_inline_directives_and_tool_bodies() {
        let mut rows = vec![
            row(1, "Fetches \u{03b1} page. {@macro cached}"),
            row(2, "Before {@nodoc} after."),
            row(3, "{@template fetch}"),
            row(4, "{@tool snippet}"),
            row(5, "var x = 1;"),
            row(6, "{@end-tool}"),
            row(7, "End."),
        ];
        read_dart(&mut rows);
        assert_eq!(rows[0].text, "Fetches \u{03b1} page.");
        assert_eq!(rows[0].columns.len(), rows[0].text.len());
        assert_eq!(rows[0].role, None);
        assert_eq!(rows[1].text, "Before after.");
        assert_eq!(rows[1].columns.len(), rows[1].text.len());
        assert_eq!(rows[2].role, Some(Role::Markup));
        assert_eq!(rows[3].role, Some(Role::Markup));
        assert_eq!(rows[4].role, Some(Role::Code));
        assert_eq!(rows[5].role, Some(Role::Code));
        assert_eq!(rows[6].role, None);
    }

    #[test]
    fn marks_fenced_and_indented_code() {
        let mut rows = vec![row(1, "Intro."), row(2, ""), row(3, "```dart"), row(4, "print(1);"), row(5, "```")];
        read_dart(&mut rows);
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
