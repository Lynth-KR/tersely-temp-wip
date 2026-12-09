// SPDX-License-Identifier: MIT
//! Tersely shares these helpers for lines, characters and columns, and for inline code spans, across its modules.

mod directives;
mod tags;

use std::borrow::Cow;
use std::sync::LazyLock;

use regex::Regex;

pub(crate) use directives::{
    directive_find_first, directive_find_ranges, directive_match_start, directive_strip_all, is_tool_marker,
};
pub(crate) use tags::{DocTag, TagKind, Tags, label_of, match_tag, tag_of};

/// This pattern matches what leads the first line of a Markdown block: indentation, quote marks and a list marker.
pub(crate) static LINE_LEAD_RE: LazyLock<Regex> = LazyLock::new(|| {
    crate::extract::compile_regex(r"\A[ \t]*(?:>[ \t]?)*(?:(?:[-*+]|\d{1,9}[.)])[ \t]+(?:\[[ xX]\][ \t]+)?)?")
});

/// This pattern matches what leads each later line of a Markdown block: indentation and quote marks.
pub(crate) static CONTINUATION_LEAD_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::extract::compile_regex(r"\A[ \t]*(?:>[ \t]?)*[ \t]*"));

static LICENSE_RE: LazyLock<Regex> = LazyLock::new(|| {
    crate::extract::compile_regex(r"SPDX-License-Identifier:|SPDX-FileCopyrightText:|REUSE-Ignore(Start|End)")
});

static SPAN_RE: LazyLock<Regex> = LazyLock::new(|| crate::extract::compile_regex(r"`[^`]*`"));

static CODE_LIKE_RE: LazyLock<Regex> = LazyLock::new(|| {
    crate::extract::compile_regex(
        r"[{}]\s*\z|\)\s*;\s*\z|\A\s*(?:fn|pub fn|def|let mut|#include|from \S+ import)\s|\A\s*import \w+\z",
    )
});

pub(crate) static LIST_ITEM_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::extract::compile_regex(r"\A\s*(?:[-*]|\d+\.)\s"));

/// Returns the 1-based character column of the byte `offset` in `line`.
/// The offset can lie past the end of `line`.
/// A finding reports this column, which counts characters.
pub(crate) fn char_column(line: &str, offset: usize) -> usize {
    let end = line.floor_char_boundary(offset);
    line[..end].chars().count() + offset.saturating_sub(line.len()) + 1
}

/// Returns UTF-8 byte `(start, end)` ranges of inline backtick spans in `text`.
pub(crate) fn span_ranges(text: &str) -> Vec<(usize, usize)> {
    SPAN_RE.find_iter(text).map(|m| (m.start(), m.end())).collect()
}

/// Replaces inline backtick spans in `text` with spaces of matching byte length.
pub(crate) fn blank_spans(text: &str) -> String {
    SPAN_RE.replace_all(text, |caps: &regex::Captures<'_>| " ".repeat(caps[0].len())).into_owned()
}

/// Replaces inline backtick spans in `text` with ` CODE ` placeholders.
pub(crate) fn replace_spans_with_code(text: &str) -> Cow<'_, str> {
    SPAN_RE.replace_all(text, " CODE ")
}

/// Reports whether `text` contains a REUSE license or copyright marker.
pub(crate) fn is_license(text: &str) -> bool {
    LICENSE_RE.is_match(text)
}

/// Reports whether `text` matches a commented-out code line outside backtick spans.
pub(crate) fn is_code_like(text: &str) -> bool {
    let clean = replace_spans_with_code(text);
    CODE_LIKE_RE.is_match(&clean)
}

/// Reports whether `text` opens with a bullet or numbered list marker.
pub(crate) fn is_list_item(text: &str) -> bool {
    LIST_ITEM_RE.is_match(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn char_column_counts_the_characters_before_a_byte_offset() {
        assert_eq!(char_column("a\u{e9}\u{20ac}b", 0), 1);
        assert_eq!(char_column("a\u{e9}\u{20ac}b", 3), 3);
        assert_eq!(char_column("a\u{e9}\u{20ac}b", 6), 4);
        assert_eq!(char_column("a\u{e9}\u{20ac}b", 7), 5);
        assert_eq!(char_column("a\u{e9}\u{20ac}b", 9), 7);
    }

    #[test]
    fn code_like_text_and_blank_spans_work() {
        assert!(is_code_like("fn foo() {"));
        assert!(!is_code_like("Mention `fn foo() {` in prose."));
        assert_eq!(blank_spans("a `bc` d"), "a      d");
    }
}
