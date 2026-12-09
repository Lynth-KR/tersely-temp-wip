// SPDX-License-Identifier: MIT AND (MIT OR Apache-2.0)
//! This module reads rustdoc comments (`///`, `//!`, `/** */`, and `/*! */`).
//!
//! It gives pulldown-cmark the text that rustdoc gives it.
//! The lexer keeps the text of a comment as it stands after the marker, and `add_doc_fragment` removes the indent that
//! `unindent_doc_fragments` finds over all lines.
//! `source_text` reads the text from the source as the lexer does, so no space goes before that pass.

use std::collections::BTreeMap;

use crate::extract::comments::doc_formats::cmark::{Tool, read_body, unindent_rustdoc};
use crate::extract::comments::doc_formats::{DocFormat, DocStyle, Edited, Row};
use crate::extract::comments::extract::{Comment, Language};
use crate::extract::document::places_of;
use crate::extract::text::Tags;

/// Marks fenced code, indented code, and link definitions in a rustdoc comment.
/// Project tags need no rule, because rustdoc has no tags: a tag at an indent of four columns is code there too.
fn read_rust(rows: &mut [Row]) {
    unindent_rustdoc(rows);
    read_body(rows, Tool::Rustdoc, |_| {});
}

/// Returns the text after the marker of a line comment, with the columns of its bytes.
/// The lexer takes the content of `///` and `//!` from the byte after the marker, as `rustc_parse::lexer` does.
/// The space after the marker belongs to the text.
fn line_fragment(line: &str, marker: &str) -> Option<Edited> {
    let lead = line.len() - line.trim_start().len();
    let start = lead + marker.len();
    line[lead..].starts_with(marker).then(|| (line[start..].to_string(), places_of(&line[start..], start)))
}

/// This is a part of a block doc comment on one source line: the byte range of the line that holds its text.
struct Part {
    /// This is the index of the line in `block`.
    index: usize,
    start: usize,
    end: usize,
}

/// Finds the end of the block comment that opens at byte `open` of line `first` of `block`, as the lexer finds it.
/// It returns the parts of the content, and the index in `block` after the line where the comment ends.
/// `rustc_lexer` nests `/* */`, and an unterminated comment ends at the last line.
fn block_parts(lines: &[&str], first: usize, open: usize) -> Option<(Vec<Part>, usize)> {
    let mut parts = Vec::new();
    let mut depth = 1usize;
    for (index, line) in lines.iter().enumerate().skip(first) {
        let begin = if index == first { open + 3 } else { 0 };
        let bytes = line.as_bytes();
        let mut at = begin;
        while at < bytes.len() {
            match bytes.get(at..at + 2) {
                Some(b"/*") => {
                    depth += 1;
                    at += 2;
                }
                Some(b"*/") => {
                    depth -= 1;
                    if depth == 0 {
                        // Another comment on the line is beyond what the parts tell.
                        if line[at + 2..].contains("/*") {
                            return None;
                        }
                        parts.push(Part { index, start: begin, end: at });
                        return Some((parts, index + 1));
                    }
                    at += 2;
                }
                _ => at += 1,
            }
        }
        parts.push(Part { index, start: begin, end: line.len() });
    }
    Some((parts, lines.len()))
}

/// Removes from `parts` what `beautify_doc_string` removes from the content of a block doc comment.
/// The content of a block comment on one line stays as it is.
fn beautify(lines: &[&str], parts: &mut Vec<Part>) {
    if parts.len() < 2 {
        return;
    }
    // `str::lines` gives no empty line after the last newline.
    if parts.last().is_some_and(|part| part.start == part.end) {
        parts.pop();
    }
    let text = |part: &Part| &lines[part.index][part.start..part.end];
    // `get_vertical_trim` drops a first line of stars, and an empty line counts as one, and a last line of stars.
    let mut from = 0;
    let mut to = parts.len();
    if parts.first().is_some_and(|part| text(part).chars().all(|c| c == '*')) {
        from = 1;
    }
    if to > from && parts.last().is_some_and(|part| !text(part).is_empty() && text(part).chars().all(|c| c == '*')) {
        to -= 1;
    }
    parts.truncate(to);
    let mut kept = parts.split_off(from);
    let Some(prefix) = horizontal_trim(lines, &kept) else {
        *parts = kept;
        return;
    };
    // `beautify_doc_string` removes `[ \t]*\*` from each line that starts with it, and one more star of a block.
    for part in &mut kept {
        let line = text(part);
        if let Some(rest) = line.strip_prefix(prefix.as_str()) {
            part.start += prefix.len();
            if rest == "*" || rest.starts_with("* ") || rest.starts_with("**") {
                part.start += 1;
            }
        }
    }
    *parts = kept;
}

/// Returns the prefix that `get_horizontal_trim` of `beautify_doc_string` finds for a block comment, or `None`.
fn horizontal_trim(lines: &[&str], parts: &[Part]) -> Option<String> {
    let texts: Vec<&str> = parts.iter().map(|part| &lines[part.index][part.start..part.end]).collect();
    // The first line counts only when it starts with a star, and the blank lines at both ends do not count.
    let mut from = usize::from(texts.first().is_some_and(|line| !line.trim_start().starts_with('*')));
    let mut to = texts.len();
    while from < to && texts[from].trim().is_empty() {
        from += 1;
    }
    while to > from && texts[to - 1].trim().is_empty() {
        to -= 1;
    }
    let mut star = usize::MAX;
    let mut first = true;
    for line in &texts[from..to] {
        for (at, c) in line.chars().enumerate() {
            if at > star || !"* \t".contains(c) {
                return None;
            }
            if c == '*' {
                if first {
                    star = at;
                    first = false;
                } else if star != at {
                    return None;
                }
                break;
            }
        }
        if star >= line.len() {
            return None;
        }
    }
    Some(texts[from..to].first()?[..star].to_string())
}

/// Returns the text and the columns of each line of the block doc comments in `block`, as rustdoc reads them.
fn block_fragments(lines: &[&str], block: &[usize], marker: &str) -> Option<Vec<Edited>> {
    let mut rows: Vec<Edited> = vec![(String::new(), Vec::new()); block.len()];
    let mut at = 0;
    while at < block.len() {
        let line = lines[at];
        let open = line.len() - line.trim_start().len();
        if !line[open..].starts_with(marker) {
            return None;
        }
        let (mut parts, next) = block_parts(lines, at, open)?;
        beautify(lines, &mut parts);
        for part in parts {
            let text = &lines[part.index][part.start..part.end];
            rows[part.index] = (text.to_string(), places_of(text, part.start));
        }
        at = next;
    }
    Some(rows)
}

pub(crate) struct RustDoc;

impl DocFormat for RustDoc {
    fn languages(&self) -> &'static [Language] {
        &[Language::Rust]
    }

    fn markers(&self) -> &'static [&'static str] {
        &["///", "//!", "/**", "/*!"]
    }

    fn source_text(
        &self,
        lines: &[String],
        comments: &BTreeMap<usize, Comment>,
        block: &[usize],
    ) -> Option<Vec<Edited>> {
        let marker = comments.get(block.first()?)?.marker.as_str();
        if block.iter().any(|number| comments.get(number).is_none_or(|comment| comment.after_code.is_some())) {
            return None;
        }
        let source: Vec<&str> =
            block.iter().map(|&number| lines.get(number - 1).map(String::as_str)).collect::<Option<_>>()?;
        match marker {
            "///" | "//!" => source.iter().map(|line| line_fragment(line, marker)).collect(),
            _ => block_fragments(&source, block, marker),
        }
    }

    fn read(&self, rows: &mut [Row], _tags: &Tags, _style: DocStyle) {
        read_rust(rows);
    }
}
#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::extract::comments::classify::NotProseReason;
    use crate::extract::comments::doc_formats::Role;
    use crate::extract::comments::doc_formats::testing::{TestResult, prose_of, read};
    use crate::extract::comments::extract::{comments_of, language_of};
    use crate::extract::document::Segment;
    use crate::extract::document::places_of;

    fn row(number: usize, text: &str) -> Row {
        let cols = places_of(text, 0);
        Row::new(number, text.to_string(), cols, "///")
    }

    #[test]
    fn marks_fenced_indented_code_and_link_definitions() {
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
        read_rust(&mut rows);
        assert_eq!(rows[0].role, None);
        assert_eq!(rows[2].role, Some(Role::Code));
        assert_eq!(rows[3].role, Some(Role::Code));
        assert_eq!(rows[4].role, Some(Role::Code));
        assert_eq!(rows[6].role, Some(Role::Code));
        assert_eq!(rows[8].role, Some(Role::Markup));
    }

    #[test]
    fn unindents_shared_indent_and_keeps_list_paragraphs_prose() {
        let mut rows = vec![
            row(1, "    Items \u{03b1}:"),
            row(2, ""),
            row(3, "    - First item."),
            row(4, ""),
            row(5, "        Nested paragraph."),
        ];
        read_rust(&mut rows);
        assert_eq!(rows[0].text, "Items \u{03b1}:");
        assert_eq!(rows[0].columns, places_of("Items \u{03b1}:", 4));
        assert_eq!(rows[2].role, None);
        assert_eq!(rows[4].text, "    Nested paragraph.");
        assert_eq!(rows[4].role, Some(Role::Prose));
    }

    #[test]
    fn a_project_tag_at_four_columns_is_code_as_in_rustdoc() {
        let mut rows =
            vec![row(1, "Does a thing."), row(2, ""), row(3, "    @note The tag is code."), row(4, "    let x = 1;")];
        read_rust(&mut rows);
        assert_eq!(rows[2].role, Some(Role::Code));
        assert_eq!(rows[3].role, Some(Role::Code));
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

    /// Returns the text that rustdoc passes to pulldown-cmark for each row of the first doc block of `src`.
    /// It checks that each character holds the column of its place in the source line.
    fn passed(src: &str) -> TestResult<Vec<String>> {
        Ok(passed_rows(src)?.into_iter().map(|row| row.text).collect())
    }

    /// Returns the rows that `passed` describes, with their columns.
    fn passed_rows(src: &str) -> TestResult<Vec<Row>> {
        let comments = comments_of("a.rs", src).ok_or("no comments")?;
        let lines: Vec<String> = src.lines().map(str::to_string).collect();
        let numbers: Vec<usize> = comments.keys().copied().collect();
        let texts = RustDoc.source_text(&lines, &comments, &numbers).ok_or("no source text")?;
        let mut rows: Vec<Row> = numbers
            .iter()
            .zip(texts)
            .map(|(&number, (text, columns))| Row::new(number, text, columns, &comments[&number].marker))
            .collect();
        unindent_rustdoc(&mut rows);
        for row in &rows {
            assert_eq!(row.columns.len(), row.text.len(), "{row:?}");
            for (at, ch) in row.text.char_indices() {
                let column = usize::try_from(row.columns[at].ok_or("no column")?)?;
                assert!(lines[row.number - 1][column..].starts_with(ch), "{ch:?} of row {}", row.number);
            }
        }
        Ok(rows)
    }

    #[test]
    fn a_line_without_the_space_decides_the_indent_of_the_others() -> TestResult {
        // `unindent_doc_fragments` uses the minimum of the text after `///`, so `///code` leaves the others whole.
        assert_eq!(passed("///code\n///     code\nfn f() {}\n")?, ["code", "     code"]);
        assert_eq!(passed("/// a\n///b\n/// c\nfn f() {}\n")?, [" a", "b", " c"]);
        Ok(())
    }

    #[test]
    fn code_starts_four_columns_after_the_indent_that_rustdoc_removes() -> TestResult {
        let code_lines = |src: &str| -> TestResult<Vec<usize>> {
            let classified = read("a.rs", src, &Tags::default())?;
            Ok(classified
                .not_prose
                .iter()
                .filter(|(_, reason)| **reason == NotProseReason::Code)
                .map(|(&n, _)| n)
                .collect())
        };
        assert_eq!(code_lines("/// a\n///\n///     code\nfn f() {}\n")?, [3]);
        assert_eq!(code_lines("///a\n///\n///     code\nfn f() {}\n")?, [3]);
        assert_eq!(code_lines("/// a\n///\n///    four\nfn f() {}\n")?, Vec::<usize>::new());
        // The bare line leaves the four spaces whole, so they are code, and with the space they are not.
        assert_eq!(code_lines("///a\n///\n///    four\nfn f() {}\n")?, [3]);
        Ok(())
    }

    #[test]
    fn the_columns_keep_the_places_of_the_source_after_the_unindent() -> TestResult {
        let rows = passed_rows("/// \u{e9}a\n///  b\nfn f() {}\n")?;
        assert_eq!(rows[0].columns, [Some(4), Some(4), Some(6)]);
        assert_eq!(rows[1].columns, [Some(4), Some(5)]);
        let rows = passed_rows("///a\n///  b\nfn f() {}\n")?;
        assert_eq!(rows[1].columns, [Some(3), Some(4), Some(5)]);
        let rows = passed_rows("    /**\n     * a\n     */\n    fn f() {}\n")?;
        assert_eq!(rows[1].text, "a");
        assert_eq!(rows[1].columns, [Some(7)]);
        let rows = passed_rows("//!\ta\n//!\t\tb\n")?;
        assert_eq!((rows[0].text.as_str(), rows[1].text.as_str()), ("a", "\tb"));
        assert_eq!((rows[0].columns.clone(), rows[1].columns.clone()), (vec![Some(4)], vec![Some(4), Some(5)]));
        Ok(())
    }

    #[test]
    fn all_lines_without_the_space_keep_their_text() -> TestResult {
        assert_eq!(passed("///a\n///  b\n///c\nfn f() {}\n")?, ["a", "  b", "c"]);
        Ok(())
    }

    #[test]
    fn blank_lines_decide_no_indent_and_keep_their_blanks() -> TestResult {
        // `unindent_doc_fragments` skips a line of white space, and `add_doc_fragment` leaves it as it is.
        assert_eq!(passed("///   a\n///\n///    \n///   b\nfn f() {}\n")?, ["a", "", "    ", "b"]);
        Ok(())
    }

    #[test]
    fn spaces_and_tabs_count_as_one_character_each() -> TestResult {
        assert_eq!(passed("/// a\n///\tb\nfn f() {}\n")?, ["a", "b"]);
        assert_eq!(passed("///\ta\n///    b\nfn f() {}\n")?, ["a", "   b"]);
        Ok(())
    }

    #[test]
    fn an_inner_line_comment_is_read_as_an_outer_one() -> TestResult {
        assert_eq!(passed("//!code\n//!     code\n")?, ["code", "     code"]);
        assert_eq!(passed("//! \u{e9}a\n//!  b\n")?, ["\u{e9}a", " b"]);
        Ok(())
    }

    #[test]
    fn a_block_comment_on_one_line_keeps_its_spaces_to_the_close() -> TestResult {
        // `beautify_doc_string` changes nothing when the content has no newline.
        assert_eq!(passed("/** a */\nfn f() {}\n")?, ["a "]);
        assert_eq!(passed("/*!a*/\n")?, ["a"]);
        Ok(())
    }

    #[test]
    fn a_block_comment_loses_its_stars_and_its_edge_lines() -> TestResult {
        // `get_vertical_trim` drops the empty first line, `get_horizontal_trim` the stars.
        let src = "/**\n * a\n *\n *     code\n */\nfn f() {}\n";
        assert_eq!(passed(src)?, ["", "a", "", "    code", ""]);
        // The star of the last line goes with `get_vertical_trim`, when the line holds stars only.
        assert_eq!(passed("/**\n * a\n **/\n")?, ["", "a", ""]);
        Ok(())
    }

    #[test]
    fn a_block_comment_without_stars_decides_its_indent_by_the_minimum() -> TestResult {
        assert_eq!(passed("/** a\n\nb\n*/\n")?, [" a", "", "b"]);
        assert_eq!(passed("/**\n    a\n\n      b\n*/\n")?, ["", "a", "", "  b"]);
        Ok(())
    }

    #[test]
    fn a_star_line_that_the_rule_does_not_accept_stays_whole() -> TestResult {
        // `get_horizontal_trim` stops when one line has no star, so no line loses one.
        assert_eq!(passed("/**\n * a\n b\n */\n")?, ["", "* a", "b", " "]);
        Ok(())
    }

    #[test]
    fn a_nested_block_comment_ends_at_its_matching_close() -> TestResult {
        assert_eq!(passed("/**\n * a /* b */ c\n */\n")?, ["", "a /* b */ c", ""]);
        Ok(())
    }

    #[test]
    fn language_of_the_rustdoc_reader_is_rust() {
        assert_eq!(language_of("a.rs"), Some(Language::Rust));
    }
}
