// SPDX-License-Identifier: MIT
//! This module reads Go doc comments (`//` and `/* */` blocks before declarations).

use std::collections::{BTreeMap, HashSet};
use std::sync::LazyLock;

use fancy_regex::Regex as FancyRegex;
use regex::Regex;

use crate::comments::classify::blocks;
use crate::comments::doc_formats::inline::backtick_ends;
use crate::comments::doc_formats::{DocFormat, DocStyle, Edited, Role, Row};
use crate::comments::extract::Comment;
use crate::comments::extract::Language;
use crate::text::{Tags, char_column};

static DECLARATION_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"\A(?:package|func|type|var|const)\b"));

static LIST_ITEM_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::compile_regex(r"\A\s*(?:[-*+\u{2022}]|\d+[.)])[ \t]+\S"));

static DOC_LINK_RE: LazyLock<FancyRegex> = LazyLock::new(|| {
    crate::compile_fancy_regex(
        r"(?<![\w\])])\[\*?(?:[\w-]+/)*(?=[^\]]*[A-Z.])[A-Za-z_]\w*(?:\.[A-Za-z_]\w*)*\](?![\w(\[])",
    )
});

static LINK_DEFINITION_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::compile_regex(r"\A\[[^\]]*\]:[ \t]+[A-Za-z][A-Za-z0-9+.-]*://"));

static GO_OUTPUT_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"\A\s*(?:Unordered output|Output):"));

/// This pattern matches a character of a Go identifier.
/// Such a character is a letter (`L`), a decimal digit (`Nd`) or `_`, as the Go specification defines it.
static IDENTIFIER_CHAR_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"\A[\p{L}\p{Nd}_]\z"));

// A Go doc comment can open with A, An or The before the name, such as `A Client does ...`.
static FIRST_WORD_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"\A\s*(?:(?:A|An|The)\s+)?(\w+)"));

/// Marks expected output lines in Go example tests as code.
pub(crate) fn mark_example_output(comments: &mut BTreeMap<usize, Comment>) {
    let re = &*GO_OUTPUT_RE;
    let mut inside = false;
    let mut prev_number: Option<usize> = None;
    for (&number, comment) in comments.iter_mut() {
        let prev_in = number > 0 && prev_number == Some(number - 1);
        inside = (inside && prev_in) || re.is_match(&comment.text);
        if inside && comment.after_code.is_none() {
            comment.code = true;
        }
        prev_number = Some(number);
    }
}

/// Reports whether `line` holds `word` as a whole word, with no word character on either side.
fn has_word(line: &str, word: &str) -> bool {
    let is_word = |ch: char| IDENTIFIER_CHAR_RE.is_match(ch.encode_utf8(&mut [0; 4]));
    line.match_indices(word).any(|(at, _)| {
        !line[..at].chars().next_back().is_some_and(is_word)
            && !line[at + word.len()..].chars().next().is_some_and(is_word)
    })
}

/// Collects `(line, column)` locations where a Go doc comment opens with the name of the declared identifier.
pub(crate) fn go_doc_names(lines: &[String], comments: &BTreeMap<usize, Comment>) -> HashSet<(usize, usize)> {
    let mut found = HashSet::new();
    let fw_re = &*FIRST_WORD_RE;
    for block in blocks(lines, comments, None, None) {
        let (Some(&first_num), Some(&last)) = (block.first(), block.last()) else {
            continue;
        };
        let Some(first) = comments.get(&first_num) else {
            continue;
        };
        if first.after_code.is_some() || last >= lines.len() {
            continue;
        }
        let Some(caps) = fw_re.captures(&first.text) else {
            continue;
        };
        let word = &caps[1];
        if has_word(&lines[last], word) {
            let line = &lines[first_num - 1];
            if let Some(m_pos) = line.find(&first.marker) {
                let after = m_pos + first.marker.len();
                if let Some(rel) = line[after..].find(word) {
                    found.insert((first_num, char_column(line, after + rel)));
                }
            }
        }
    }
    found
}

fn last_line(lines: &[String], block: &[usize]) -> Option<usize> {
    let &first_num = block.first()?;
    let &last_num = block.last()?;
    let first_idx = first_num.checked_sub(1)?;
    let last_idx = last_num.checked_sub(1)?;
    let first = lines.get(first_idx)?;
    if first.starts_with("//") {
        return Some(last_idx);
    }
    if !first.starts_with("/*") {
        return None;
    }
    for (index, line) in lines.iter().enumerate().skip(last_idx) {
        let start = if index == first_idx { 2 } else { 0 };
        if line.get(start..).is_some_and(|rest| rest.contains("*/")) {
            return line.trim_end().ends_with("*/").then_some(index);
        }
    }
    None
}

/// Reports whether a comment block starts at column zero right before a declaration.
fn declares(lines: &[String], block: &[usize]) -> bool {
    let Some(end) = last_line(lines, block) else {
        return false;
    };
    lines.get(end + 1).is_some_and(|line| DECLARATION_RE.is_match(line))
}

fn indented(text: &str) -> bool {
    text.starts_with(' ') || text.starts_with('\t')
}

fn is_list(text: &str) -> bool {
    LIST_ITEM_RE.is_match(text)
}

/// Wraps each Go doc link in backticks while keeping source column mappings aligned.
fn clean_go(text: &str, columns: &[Option<u32>]) -> Option<Edited> {
    backtick_ends(text, columns, DOC_LINK_RE.find_iter(text).flatten().map(|m| (m.start(), m.end())))
}

/// Returns the byte length of the leading whitespace that every non-blank row shares, character by character.
fn common_lead(rows: &[Row]) -> usize {
    let mut leads = rows.iter().filter(|row| !row.blank()).map(|row| {
        let rest = row.text.trim_start_matches(char::is_whitespace);
        &row.text[..row.text.len() - rest.len()]
    });
    let Some(first) = leads.next() else {
        return 0;
    };
    leads.fold(first.len(), |common, lead| {
        first[..common].chars().zip(lead.chars()).take_while(|(a, b)| a == b).map(|(ch, _)| ch.len_utf8()).sum()
    })
}

/// Classifies the rows of a Go doc comment according to `go/doc/comment` spans.
fn read_go(rows: &mut [Row]) {
    // `common_lead` compares the leads character by character, so a tab and spaces share no indent.
    // Indented code after a tab stays code.
    let common = common_lead(rows);
    if common > 0 {
        for row in rows.iter_mut() {
            if !row.blank() {
                row.trim_leading(common);
            }
        }
    }
    let mut index = 0usize;
    while index < rows.len() {
        if rows[index].blank() {
            index += 1;
            continue;
        }
        let start = index;
        if indented(&rows[start].text) {
            index += 1;
            while index < rows.len() && (rows[index].blank() || indented(&rows[index].text)) {
                index += 1;
            }
            let mut end = index;
            while rows[end - 1].blank() {
                end -= 1;
            }
            if is_list(&rows[start].text) {
                let base = rows[start..end].iter().filter(|row| !row.blank()).map(Row::indent).min().unwrap_or(0);
                for row in &mut rows[start..end] {
                    if !row.blank() {
                        let start = row.text.floor_char_boundary(base);
                        row.prose_at(start);
                    }
                }
            } else {
                for row in &mut rows[start..end] {
                    row.role = Some(Role::Code);
                }
            }
            index = end;
            continue;
        }
        index += 1;
        while index < rows.len() && !rows[index].blank() && !indented(&rows[index].text) {
            index += 1;
        }
        if rows[start..index].iter().all(|row| LINK_DEFINITION_RE.is_match(&row.text)) {
            for row in &mut rows[start..index] {
                row.role = Some(Role::Markup);
            }
        }
    }
}

pub(crate) struct GoDoc;

impl DocFormat for GoDoc {
    fn languages(&self) -> &'static [Language] {
        &[Language::Go]
    }

    fn markers(&self) -> &'static [&'static str] {
        &["//", "/*"]
    }

    fn matches(&self, _style: DocStyle, lines: &[String], block: &[usize]) -> bool {
        declares(lines, block)
    }

    fn read(&self, rows: &mut [Row], _tags: &Tags, _style: DocStyle) {
        read_go(rows);
    }

    fn clean(&self, text: &str, columns: &[Option<u32>]) -> Option<Edited> {
        clean_go(text, columns)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::comments::classify::NotProseReason;
    use crate::comments::doc_formats::testing::applied;
    use crate::comments::doc_formats::testing::{TestResult, prose_of, read, reasons_of};
    use crate::document::Segment;
    use crate::document::places_of;

    fn row(number: usize, text: &str) -> Row {
        let cols = places_of(text, 0);
        Row::new(number, text.to_string(), cols, "//")
    }

    #[test]
    fn declares_checks_column_zero_and_trailing_code() {
        let lines: Vec<String> = vec![
            "// Package doc.".into(),
            "package http".into(),
            "// Indented note.".into(),
            "  // Not col zero.".into(),
            "func F() {}".into(),
            "/*".into(),
            " * Type doc.".into(),
            "*/".into(),
            "type T int".into(),
            "/* Bad */ var x = 1".into(),
            "var Y = 2".into(),
        ];
        assert!(declares(&lines, &[1]));
        assert!(!declares(&lines, &[3]));
        assert!(!declares(&lines, &[4]));
        assert!(declares(&lines, &[6, 7]));
        assert!(!declares(&lines, &[10]));
    }

    #[test]
    fn names_a_declaration_only_by_a_whole_word() -> TestResult {
        let named = "// Client does a thing.\nfunc Client() {}\n";
        let longer = "// Client does a thing.\nfunc ClientPool() {}\n";
        let prefixed = "// Client does a thing.\nfunc NewClient() {}\n";
        let other = "// Client does a thing.\nfunc \u{03b1}Client() {}\n";
        for (text, expected) in [(named, true), (longer, false), (prefixed, false), (other, false)] {
            let lines: Vec<String> = text.lines().map(str::to_string).collect();
            let comments = crate::comments::extract::comments_of("a.go", text).ok_or("no comments")?;
            assert_eq!(go_doc_names(&lines, &comments).contains(&(1, 4)), expected, "{text}");
        }
        Ok(())
    }

    #[test]
    fn declares_handles_multiline_block_with_empty_closing_line() {
        let lines: Vec<String> = vec!["/*".into(), "Name does a thing.".into(), "*/".into(), "const C = 1".into()];
        assert!(declares(&lines, &[1, 2]));
        let trailing: Vec<String> =
            vec!["/*".into(), "Name does a thing.".into(), "*/ var x = 1".into(), "var Y = 2".into()];
        assert!(!declares(&trailing, &[1, 2]));
    }

    #[test]
    fn cleans_doc_links_and_preserves_prose_links_and_unicode_columns() {
        let line = "See \u{03b1} [Client], [http.Client], [*bufio.Writer], [encoding/json.Marshal], [text], and [Page](https://x).";
        let cols = places_of(line, 0);
        let (cleaned, out_cols) = applied(clean_go, line, &cols);
        assert_eq!(
            cleaned,
            "See \u{03b1} `Client`, `http.Client`, `*bufio.Writer`, `encoding/json.Marshal`, [text], and [Page](https://x)."
        );
        assert_eq!(out_cols, cols);
    }

    #[test]
    fn classifies_lists_code_and_link_definitions() {
        let mut rows = vec![
            row(1, "  Package http does things."),
            row(2, ""),
            row(3, "    - first item"),
            row(4, "      continued here"),
            row(5, "    - second item"),
            row(6, ""),
            row(7, "  Example:"),
            row(8, ""),
            row(9, "  \tx := f()"),
            row(10, ""),
            row(11, "  [text]: https://example.com/a"),
        ];
        read_go(&mut rows);
        assert_eq!(rows[0].text, "Package http does things.");
        assert_eq!(rows[0].role, None);
        assert_eq!(rows[2].role, Some(Role::Prose));
        assert_eq!(rows[2].start, 2);
        assert!(!rows[2].begin);
        assert_eq!(rows[3].role, Some(Role::Prose));
        assert_eq!(rows[3].start, 2);
        assert_eq!(rows[4].role, Some(Role::Prose));
        assert_eq!(rows[4].start, 2);
        assert_eq!(rows[6].role, None);
        assert_eq!(rows[8].role, Some(Role::Code));
        assert_eq!(rows[10].role, Some(Role::Markup));
    }

    #[test]
    fn handles_mixed_leading_whitespace_without_overstripping() {
        let mut rows = vec![row(1, "  Summary."), row(2, ""), row(3, "\tcode()")];
        read_go(&mut rows);
        assert_eq!(rows[0].text, "  Summary.");
        assert_eq!(rows[2].text, "\tcode()");
        assert_eq!(rows[2].role, Some(Role::Code));
    }

    const BLOCK_DOC: &str = concat!(
        "/*\nPackage http does things.\n\n# Heading\n\nIt has [Client] and [text] links:\n\n",
        "  - first item is long\n    continued here\n  - second item\n\nFor example:\n\n\tx := f()\n\n",
        "[text]: https://example.com/a\n*/\npackage http\n"
    );

    const LINE_DOC: &str = concat!(
        "// Package http does things.\n//\n// # Heading\n//\n// It has [Client] and [text] links:\n//\n",
        "//   - first item is long\n//     continued here\n//   - second item\n//\n// For example:\n//\n",
        "//\tx := f()\n//\tif x { }\n//\n// [text]: https://example.com/a\npackage http\n"
    );

    const LISTED_PROSE: &str = concat!(
        "Package http does things.\n\n# Heading\n\nIt has `Client` and [text] links:\n\n",
        "- first item is long\n  continued here\n- second item\n\nFor example:"
    );

    fn segments_of(text: &str) -> TestResult<Vec<String>> {
        Ok(read("a.go", text, &Tags::default())?.segments.iter().map(Segment::text).collect())
    }

    fn not_prose_of(text: &str) -> TestResult<BTreeMap<usize, NotProseReason>> {
        reasons_of("a.go", text, &Tags::default())
    }

    fn has_code(text: &str) -> TestResult<bool> {
        Ok(not_prose_of(text)?.values().any(|reason| *reason == NotProseReason::Code))
    }

    #[test]
    fn spans_are_prose_code_and_link_definitions_in_a_block_comment() -> TestResult {
        assert_eq!(segments_of(BLOCK_DOC)?, [LISTED_PROSE]);
        assert_eq!(
            not_prose_of(BLOCK_DOC)?,
            BTreeMap::from([(14, NotProseReason::Code), (16, NotProseReason::Markup)])
        );
        Ok(())
    }

    #[test]
    fn spans_are_prose_code_and_link_definitions() -> TestResult {
        assert_eq!(segments_of(LINE_DOC)?, [LISTED_PROSE]);
        assert_eq!(
            not_prose_of(LINE_DOC)?,
            BTreeMap::from([(13, NotProseReason::Code), (14, NotProseReason::Code), (16, NotProseReason::Markup)])
        );
        Ok(())
    }

    #[test]
    fn the_text_may_follow_the_opening_on_its_line() -> TestResult {
        let text = "/* Name does a thing.\n\nIt does more.\n\n\tx := f()\n\ty := g()\n*/\nfunc Name() {}\n";
        assert_eq!(prose_of("a.go", text, &Tags::default())?, ["Name does a thing.\n\nIt does more."]);
        let single = "/* Name does a thing. */\nfunc Name() {}\n";
        assert_eq!(prose_of("a.go", single, &Tags::default())?, ["Name does a thing."]);
        Ok(())
    }

    #[test]
    fn only_a_comment_before_a_declaration_is_a_doc_comment_in_a_block_comment() -> TestResult {
        for text in [
            "package a\n\n/*\nA note.\n\n\tcode()\n*/\n\nvar x int\n",
            "package a\n\nfunc F() {\n\t/*\n\tA note.\n\n\t\tcode()\n\t*/\n\tg()\n}\n",
        ] {
            assert!(!has_code(text)?, "{text:?}");
        }
        Ok(())
    }

    #[test]
    fn a_declaration_other_than_a_function_takes_a_doc_comment_in_a_block_comment() -> TestResult {
        for declaration in ["type T int", "var V int", "const C = 1", "func F() {}"] {
            let text = format!("/*\nX does a thing.\n\n\tcode()\n*/\n{declaration}\n");
            assert_eq!(prose_of("a.go", &text, &Tags::default())?, ["X does a thing."], "{declaration}");
            assert_eq!(not_prose_of(&text)?, BTreeMap::from([(4, NotProseReason::Code)]), "{declaration}");
        }
        Ok(())
    }

    #[test]
    fn any_indent_makes_code() -> TestResult {
        let text = "// Name does a thing.\n//\n//  x := 1\n//\n// The end.\nfunc Name() {}\n";
        assert_eq!(prose_of("a.go", text, &Tags::default())?, ["Name does a thing.", "The end."]);
        assert_eq!(not_prose_of(text)?, BTreeMap::from([(3, NotProseReason::Code)]));
        Ok(())
    }

    #[test]
    fn a_list_of_numbers_is_prose() -> TestResult {
        let text = "// Name does a thing:\n//\n//  1. The first step.\n//  2. The second step.\nfunc Name() {}\n";
        assert_eq!(
            prose_of("a.go", text, &Tags::default())?,
            ["Name does a thing:\n\n1. The first step.\n2. The second step."]
        );
        Ok(())
    }

    #[test]
    fn only_a_comment_before_a_declaration_is_a_doc_comment() -> TestResult {
        let text = "package a\n\nfunc F() {\n\t// A comment.\n\t//\n\t//     x := f()\n\tg()\n}\n";
        assert_eq!(not_prose_of(text)?, BTreeMap::from([(6, NotProseReason::Aligned)]));
        assert_eq!(segments_of(text)?, ["A comment.\n"]);
        let separated = "package a\n\n// Note.\n//\n//   - item\n\nvar x int\n";
        assert_eq!(prose_of("a.go", separated, &Tags::default())?, ["Note."]);
        let attached = "package a\n\n// Note.\n//\n//   - item\nvar x int\n";
        assert_eq!(prose_of("a.go", attached, &Tags::default())?, ["Note.\n\n- item"]);
        Ok(())
    }

    #[test]
    fn a_declaration_other_than_a_function_takes_a_doc_comment() -> TestResult {
        for declaration in ["type T int", "var V int", "const C = 1", "func F() {}"] {
            let text = format!("// X does a thing.\n//\n//\tcode()\n{declaration}\n");
            assert_eq!(prose_of("a.go", &text, &Tags::default())?, ["X does a thing."], "{declaration}");
            assert_eq!(not_prose_of(&text)?, BTreeMap::from([(3, NotProseReason::Code)]), "{declaration}");
        }
        Ok(())
    }

    #[test]
    fn a_go_identifier_holds_letters_digits_and_underscores_only() {
        assert!(has_word("Name_2 is", "Name_2"));
        assert!(!has_word("xName is", "Name"));
        assert!(!has_word("Name1 is", "Name"));
        assert!(has_word("Name\u{301} is", "Name"));
        assert!(has_word("Name\u{203f}x is", "Name"));
        assert!(has_word("Name\u{b2} is", "Name"));
        assert!(has_word("Name\u{2167} is", "Name"));
        assert!(!has_word("Name\u{628} is", "Name"));
        assert!(!has_word("Name\u{663} is", "Name"));
        assert!(!has_word("\u{628}Name is", "Name"));
    }
}
