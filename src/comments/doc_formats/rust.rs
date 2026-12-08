// SPDX-License-Identifier: MIT
//! Reader for rustdoc comments (`///`, `//!`, `/** */`, and `/*! */`).

use crate::comments::doc_formats::commonmark::{read_commonmark, unindent};
use crate::comments::doc_formats::{DocFormat, DocStyle, Row};
use crate::comments::extract::Language;
use crate::text::Tags;

/// Marks fenced code, indented code, and link definitions in a rustdoc comment.
pub(crate) fn read_rust(rows: &mut [Row], tags: &Tags) {
    unindent(rows);
    read_commonmark(rows, tags, None);
}

/// Format reader for Rust doc comments.
pub(crate) struct RustDoc;

impl DocFormat for RustDoc {
    fn languages(&self) -> &'static [Language] {
        &[Language::Rust]
    }

    fn markers(&self) -> &'static [&'static str] {
        &["///", "//!", "/**", "/*!"]
    }

    fn read(&self, rows: &mut [Row], tags: &Tags, _style: DocStyle) {
        read_rust(rows, tags);
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::comments::classify::NotProseReason;
    use crate::comments::doc_formats::Role;
    use crate::comments::doc_formats::testing::{TestResult, prose_of, read};
    use crate::document::Segment;

    fn row(number: usize, text: &str) -> Row {
        let cols = (0..text.chars().count()).map(Some).collect();
        Row::new(number, text.to_string(), cols, "///".to_string())
    }

    #[test]
    fn marks_fenced_indented_code_and_link_definitions() {
        let tags = Tags::default();
        let mut rows = vec![
            row(1, "Returns the [`Name`] of the [Client]."),
            row(2, ""),
            row(3, "```rust"),
            row(4, "let x = 1;"),
            row(5, "```"),
            row(6, ""),
            row(7, "    let y = 2;"),
            row(8, ""),
            row(9, "[Client]: crate::Client"),
        ];
        read_rust(&mut rows, &tags);
        assert_eq!(rows[0].role, None);
        assert_eq!(rows[2].role, Some(Role::Code));
        assert_eq!(rows[3].role, Some(Role::Code));
        assert_eq!(rows[4].role, Some(Role::Code));
        assert_eq!(rows[6].role, Some(Role::Code));
        assert_eq!(rows[8].role, Some(Role::Markup));
    }

    #[test]
    fn unindents_shared_indent_and_keeps_list_paragraphs_prose() {
        let tags = Tags::default();
        let mut rows = vec![
            row(1, "    Items \u{03b1}:"),
            row(2, ""),
            row(3, "    - First item."),
            row(4, ""),
            row(5, "        Nested paragraph."),
        ];
        read_rust(&mut rows, &tags);
        assert_eq!(rows[0].text, "Items \u{03b1}:");
        assert_eq!(rows[0].columns, (4..12).map(Some).collect::<Vec<_>>());
        assert_eq!(rows[2].role, None);
        assert_eq!(rows[4].text, "    Nested paragraph.");
        assert_eq!(rows[4].role, Some(Role::Prose));
    }

    #[test]
    fn honors_project_tags_in_indented_blocks() {
        let mut tags = Tags::default();
        tags.paragraph.insert("note".to_string());
        tags.paragraph.insert("Safety:".to_string());
        let mut rows = vec![
            row(1, "Does a thing."),
            row(2, ""),
            row(3, "    @note The tag is prose."),
            row(4, ""),
            row(5, "    Safety: The label is prose."),
            row(6, ""),
            row(7, "    let x = 1;"),
        ];
        read_rust(&mut rows, &tags);
        assert_eq!(rows[2].role, Some(Role::Prose));
        assert_eq!(rows[4].role, Some(Role::Prose));
        assert_eq!(rows[6].role, Some(Role::Code));
    }

    #[test]
    fn links_and_code_follow_commonmark() -> TestResult {
        let text = concat!(
            "/// Returns the [`Name`] of the [Client], see [text](crate::Other).\n///\n/// # Examples\n///\n",
            "/// ```\n/// let x = f(1);\n/// ```\n///\n///     let y = 2;\n///\n",
            "/// [Client]: crate::Client\nfn f() {}\n"
        );
        let classified = read("a.rs", text, &Tags::default())?;
        let segments: Vec<String> = classified.segments.iter().map(Segment::text).collect();
        assert_eq!(segments, ["Returns the [`Name`] of the [Client], see [text](crate::Other).\n\n# Examples"]);
        assert_eq!(
            classified.not_prose,
            BTreeMap::from([
                (5, NotProseReason::Code),
                (6, NotProseReason::Code),
                (7, NotProseReason::Code),
                (9, NotProseReason::Code),
                (11, NotProseReason::Markup),
            ])
        );
        Ok(())
    }

    #[test]
    fn every_marker_is_read() -> TestResult {
        for text in [
            "//! Does a thing.\n//!\n//! ```\n//! x();\n//! ```\n",
            "/** Does a thing.\n\n```\nx();\n```\n*/\nfn f() {}\n",
            "/*! Does a thing.\n\n```\nx();\n```\n*/\n",
        ] {
            assert_eq!(prose_of("a.rs", text, &Tags::default())?, ["Does a thing."], "{text:?}");
        }
        Ok(())
    }

    #[test]
    fn a_line_of_four_spaces_that_continues_a_paragraph_is_prose() -> TestResult {
        let text = "/// Does a thing\n///     and goes on.\nfn f() {}\n";
        assert_eq!(prose_of("a.rs", text, &Tags::default())?, ["Does a thing\n    and goes on."]);
        Ok(())
    }

    #[test]
    fn a_longer_fence_closes_a_longer_fence_only() -> TestResult {
        let text = "/// Does a thing.\n///\n/// ````\n/// ```\n/// x();\n/// ````\n///\n/// The end.\nfn f() {}\n";
        assert_eq!(prose_of("a.rs", text, &Tags::default())?, ["Does a thing.", "The end."]);
        Ok(())
    }

    #[test]
    fn a_tag_that_the_project_does_not_name_is_code_in_an_indented_block() -> TestResult {
        let text = "/// Does a thing.\n///\n///     @main\n///     struct Example {}\nfn f() {}\n";
        assert_eq!(prose_of("a.rs", text, &Tags::default())?, ["Does a thing."]);
        Ok(())
    }

    #[test]
    fn the_code_marks_of_comments_do_not_apply() -> TestResult {
        let text = "/// Does a thing.\n///\n/// $ not code here\nfn f() {}\n";
        assert_eq!(prose_of("a.rs", text, &Tags::default())?, ["Does a thing.\n\n$ not code here"]);
        Ok(())
    }
}
