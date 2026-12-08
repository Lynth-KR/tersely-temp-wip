// SPDX-License-Identifier: MIT
//! Reader for Go doc comments (`//` and `/* */` blocks before declarations).

use std::collections::{BTreeMap, HashSet};
use std::sync::OnceLock;

use fancy_regex::Regex as FancyRegex;
use regex::Regex;

use crate::comments::classify::blocks;
use crate::comments::doc_formats::{DocFormat, DocStyle, Role, Row, byte_to_char_idx, char_to_byte_idx};
use crate::comments::extract::Comment;
use crate::comments::extract::Language;
use crate::text::Tags;

fn declaration_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"\A(?:package|func|type|var|const)\b"))
}

fn list_item_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"\A\s*(?:[-*+\u{2022}]|\d+[.)])[ \t]+\S"))
}

fn doc_link_re() -> &'static FancyRegex {
    static RE: OnceLock<FancyRegex> = OnceLock::new();
    RE.get_or_init(|| {
        crate::compile_fancy_regex(
            r"(?<![\w\])])\[\*?(?:[\w-]+/)*(?=[^\]]*[A-Z.])[A-Za-z_]\w*(?:\.[A-Za-z_]\w*)*\](?![\w(\[])",
        )
    })
}

fn link_definition_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"\A\[[^\]]*\]:[ \t]+[A-Za-z][A-Za-z0-9+.-]*://"))
}

fn go_output_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"\A\s*(?:Unordered output|Output):"))
}

fn word_char_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"\A\w\z"))
}

fn first_word_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"\A\s*(?:(?:A|An|The)\s+)?(\w+)"))
}

/// Marks expected output lines in Go example tests as code.
pub(crate) fn mark_example_output(comments: &mut BTreeMap<usize, Comment>) {
    let re = go_output_re();
    let mut inside = false;
    let mut prev_number: Option<usize> = None;
    for (&number, comment) in comments.iter_mut() {
        let prev_in = number > 0 && prev_number == Some(number - 1);
        inside = (inside && prev_in) || re.is_match(&comment.text);
        if inside && !comment.after_code {
            comment.code = true;
        }
        prev_number = Some(number);
    }
}

/// Reports whether `line` holds `word` as a whole word, with no word character on either side.
fn has_word(line: &str, word: &str) -> bool {
    let is_word = |ch: char| word_char_re().is_match(ch.encode_utf8(&mut [0; 4]));
    line.match_indices(word).any(|(at, _)| {
        !line[..at].chars().next_back().is_some_and(is_word)
            && !line[at + word.len()..].chars().next().is_some_and(is_word)
    })
}

/// Collects `(line, column)` locations where a Go doc comment opens with the name of the declared identifier.
pub(crate) fn go_doc_names(lines: &[String], comments: &BTreeMap<usize, Comment>) -> HashSet<(usize, usize)> {
    let mut found = HashSet::new();
    let fw_re = first_word_re();
    for block in blocks(lines, comments, None, None) {
        let (Some(&first_num), Some(&last)) = (block.first(), block.last()) else {
            continue;
        };
        let Some(first) = comments.get(&first_num) else {
            continue;
        };
        if first.after_code || last >= lines.len() {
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
                    let col = line[..after + rel].chars().count() + 1;
                    found.insert((first_num, col));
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
pub(crate) fn declares(lines: &[String], block: &[usize]) -> bool {
    let Some(end) = last_line(lines, block) else {
        return false;
    };
    lines.get(end + 1).is_some_and(|line| declaration_re().is_match(line))
}

fn indented(text: &str) -> bool {
    text.starts_with(' ') || text.starts_with('\t')
}

fn is_list(text: &str) -> bool {
    list_item_re().is_match(text)
}

/// Wraps each Go doc link in backticks while keeping source column mappings aligned.
pub(crate) fn clean_go(text: &str, columns: &[Option<usize>]) -> (String, Vec<Option<usize>>) {
    let mut chars: Vec<char> = text.chars().collect();
    for m in doc_link_re().find_iter(text).flatten() {
        let c_start = byte_to_char_idx(text, m.start());
        let c_end = byte_to_char_idx(text, m.end());
        if c_end > c_start {
            chars[c_start] = '`';
            chars[c_end - 1] = '`';
        }
    }
    (chars.into_iter().collect(), columns.to_vec())
}

/// Counts the leading whitespace characters that every non-blank row shares, character by character.
fn common_lead(rows: &[Row]) -> usize {
    let mut leads = rows.iter().filter(|row| !row.blank()).map(|row| {
        let rest = row.text.trim_start_matches(char::is_whitespace);
        &row.text[..row.text.len() - rest.len()]
    });
    let Some(first) = leads.next() else {
        return 0;
    };
    leads.fold(first.chars().count(), |common, lead| {
        first.chars().zip(lead.chars()).take(common).take_while(|(a, b)| a == b).count()
    })
}

/// Classifies the rows of a Go doc comment according to `go/doc/comment` spans.
pub(crate) fn read_go(rows: &mut [Row], _tags: &Tags) {
    let common = common_lead(rows);
    if common > 0 {
        for row in rows.iter_mut() {
            if !row.blank() {
                row.trim_leading_chars(common);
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
                        let byte_start = char_to_byte_idx(&row.text, base);
                        row.decide(Role::Prose, byte_start, false, false);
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
        if rows[start..index].iter().all(|row| link_definition_re().is_match(&row.text)) {
            for row in &mut rows[start..index] {
                row.role = Some(Role::Markup);
            }
        }
    }
}

/// Format reader for Go doc comments.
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

    fn read(&self, rows: &mut [Row], tags: &Tags, _style: DocStyle) {
        read_go(rows, tags);
    }

    fn clean(&self, text: &str, columns: &[Option<usize>]) -> (String, Vec<Option<usize>>) {
        clean_go(text, columns)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::comments::classify::NotProseReason;
    use crate::comments::doc_formats::testing::{TestResult, prose_of, read, reasons_of};
    use crate::document::Segment;

    fn row(number: usize, text: &str) -> Row {
        let cols = (0..text.chars().count()).map(Some).collect();
        Row::new(number, text.to_string(), cols, "//".to_string())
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
        let cols: Vec<Option<usize>> = (0..line.chars().count()).map(Some).collect();
        let (cleaned, out_cols) = clean_go(line, &cols);
        assert_eq!(
            cleaned,
            "See \u{03b1} `Client`, `http.Client`, `*bufio.Writer`, `encoding/json.Marshal`, [text], and [Page](https://x)."
        );
        assert_eq!(out_cols, cols);
    }

    #[test]
    fn classifies_lists_code_and_link_definitions() {
        let tags = Tags::default();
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
        read_go(&mut rows, &tags);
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
        let tags = Tags::default();
        let mut rows = vec![row(1, "  Summary."), row(2, ""), row(3, "\tcode()")];
        read_go(&mut rows, &tags);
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
}
