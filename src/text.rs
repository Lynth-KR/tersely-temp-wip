// SPDX-License-Identifier: MIT
//! Shared comment-marker constants, inline code span masking, tags, and directive helpers.

use std::borrow::Cow;
use std::collections::HashSet;
use std::hash::Hash;
use std::sync::LazyLock;

use regex::Regex;
use similar::{Algorithm, DiffTag, capture_diff_slices};

/// Comment markers that introduce doc comments.
pub(crate) const DOC_MARKERS: &[&str] = &["///", "//!", "/**", "/*!", "\"\"\""];

/// Comment markers that open a block comment.
pub(crate) const BLOCK_MARKERS: &[&str] = &["\"\"\"", "/*", "/**", "/*!", "--[[", "<!--"];

/// Comment markers that start a comment line as a standalone token.
pub(crate) const MARKERS: &[&str] =
    &["//", "///", "//!", "#", "--", "---", "*", "/*", "/**", "/*!", "--[[", "<!--", "\"\"\"", ";", ";;", "%"];

/// Returns the 1-based new line number of each non-equal opcode between `old` and `new`.
pub(crate) fn differences<T: Eq + Hash + Ord>(old: &[(usize, T)], new: &[(usize, T)]) -> Vec<usize> {
    let old_vals: Vec<&T> = old.iter().map(|(_, token)| token).collect();
    let new_vals: Vec<&T> = new.iter().map(|(_, token)| token).collect();
    capture_diff_slices(Algorithm::RawMyers, &old_vals, &new_vals)
        .into_iter()
        .filter(|op| op.tag() != DiffTag::Equal)
        .map(|op| if new.is_empty() { 1 } else { new[op.new_range().start.min(new.len() - 1)].0 })
        .collect()
}

/// Splits `text` into its lines, with the byte offset where each line starts.
///
/// A line ends at `\n`, and a `\r` right before that `\n` belongs to the ending.
/// A lone `\r` is a character of its line.
/// This is how git and tree-sitter count lines, so every line number of Tersely follows it.
pub(crate) fn lines_with_starts(text: &str) -> (Vec<&str>, Vec<usize>) {
    let mut lines = Vec::new();
    let mut starts = Vec::new();
    let mut start = 0;
    for raw in text.split_inclusive('\n') {
        starts.push(start);
        start += raw.len();
        let line = raw.strip_suffix('\n').map_or(raw, |body| body.strip_suffix('\r').unwrap_or(body));
        lines.push(line);
    }
    (lines, starts)
}

/// Matches what leads the first line of a Markdown block: indentation, quote marks and a list marker.
pub(crate) static LINE_LEAD_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::compile_regex(r"\A[ \t]*(?:>[ \t]?)*(?:(?:[-*+]|\d{1,9}[.)])[ \t]+(?:\[[ xX]\][ \t]+)?)?"));

/// Matches what leads each later line of a Markdown block: indentation and quote marks.
pub(crate) static CONTINUATION_LEAD_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::compile_regex(r"\A[ \t]*(?:>[ \t]?)*[ \t]*"));

/// How a project tag treats the text after it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TagKind {
    /// The tag and the rest of its line are not prose.
    Line,
    /// The tag starts a paragraph of prose.
    Paragraph,
}

/// Project tags and labels read across all comment formats and Markdown.
#[derive(Clone, Debug, Default)]
pub(crate) struct Tags {
    line: HashSet<String>,
    paragraph: HashSet<String>,
    labels: Vec<(String, TagKind)>,
}

impl Tags {
    /// Builds the tags from the names of line tags and paragraph tags, and orders the labels once.
    pub(crate) fn new<L, P, S>(line: L, paragraph: P) -> Self
    where
        L: IntoIterator<Item = S>,
        P: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let line: HashSet<String> = line.into_iter().map(Into::into).collect();
        let paragraph: HashSet<String> = paragraph.into_iter().map(Into::into).collect();
        let mut labels: Vec<(String, TagKind)> = line
            .iter()
            .map(|tag| (tag, TagKind::Line))
            .chain(paragraph.iter().map(|tag| (tag, TagKind::Paragraph)))
            .filter(|(tag, _)| tag.ends_with(':'))
            .map(|(tag, kind)| (tag.clone(), kind))
            .collect();
        labels.sort_unstable_by(|a, b| {
            a.0.cmp(&b.0).then_with(|| (a.1 == TagKind::Paragraph).cmp(&(b.1 == TagKind::Paragraph)))
        });
        labels.dedup_by(|later, first| later.0 == first.0);
        Self { line, paragraph, labels }
    }

    /// Returns the kind of the tag `name`, and a line tag wins over a paragraph tag of the same name.
    pub(crate) fn kind_of(&self, name: &str) -> Option<TagKind> {
        if self.line.contains(name) {
            Some(TagKind::Line)
        } else if self.paragraph.contains(name) {
            Some(TagKind::Paragraph)
        } else {
            None
        }
    }

    /// Reports whether `name` is a line tag or a paragraph tag.
    pub(crate) fn contains(&self, name: &str) -> bool {
        self.kind_of(name).is_some()
    }

    /// Reports whether `name` is a line tag.
    pub(crate) fn is_line(&self, name: &str) -> bool {
        self.line.contains(name)
    }

    /// Reports whether `name` is a paragraph tag.
    pub(crate) fn is_paragraph(&self, name: &str) -> bool {
        self.paragraph.contains(name)
    }
}

/// A doc tag such as `@param` or `\brief` in a row, with the text that it borrows.
pub(crate) struct DocTag<'a> {
    pub(crate) sigil: char,
    pub(crate) name: &'a str,
    pub(crate) end: usize,
}

static LICENSE_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::compile_regex(r"SPDX-License-Identifier:|SPDX-FileCopyrightText:|REUSE-Ignore(Start|End)"));

static SPAN_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"`[^`]*`"));

static CODE_LIKE_RE: LazyLock<Regex> = LazyLock::new(|| {
    crate::compile_regex(
        r"[{}]\s*\z|\)\s*;\s*\z|\A\s*(?:fn|pub fn|def|let mut|#include|from \S+ import)\s|\A\s*import \w+\z",
    )
});

static LIST_ITEM_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"\A\s*(?:[-*]|\d+\.)\s"));

/// Matches whitespace-delimited words or unsplit backtick code spans.
pub(crate) static UNIT_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"(?:[^\s`]|`[^`]*`?)+"));

/// A third-party linter directive.
/// The group `tail` of the `rubocop` directive is the text that ends it, and the directive does not own it.
const DIRECTIVE_PAT: &str = concat!(
    r"\bnoqa(?::\s*[A-Z]+[0-9]+(?:[\s,]+[A-Z]+[0-9]+)*)?",
    r"|\btype:\s*ignore(?:\[[^\]]*\])?|\bpyright:\s*ignore(?:\[[^\]]*\])?",
    r"|\bNOLINT(?:NEXTLINE|BEGIN)?(?:\([^)]*\))?",
    r"|\beslint-disable(?:-next-line|-line)?(?:\s+[\w@/-]+(?:\s*,\s*[\w@/-]+)*)?",
    r"|@ts-(?:ignore|expect-error|nocheck)|\bprettier-ignore|\bclang-format off|\bfmt:\s*(?:off|skip)",
    r"|\bshellcheck disable=[\w,]+|\bhadolint ignore=[\w,]+|\bsvelte-ignore(?:\s+[\w-]+)?",
    r"|\bpylint:\s*disable(?:-next)?=[\w,-]+|\bnolint(?::[\w,-]+)?|\blint:(?:ignore|file-ignore)\s+\S+",
    r"|#nosec\b(?:\s+G\d+(?:,G\d+)*)?|\brubocop:(?:disable|todo)\s+[\w/,\s]+?(?P<tail>\s--|\z)",
    r"|\b(?:istanbul|c8)\s+ignore(?:\s+(?:next|else|if|file|start|stop))?",
    r"|\bswiftlint:disable(?::\w+)?(?:\s+[\w ]+)?",
    r"|\bnoinspection\s+\w+|\bdeno-lint-ignore(?:-file)?(?:\s+[\w-]+)*|\bbiome-ignore\s+\S+",
);

static DIRECTIVE_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(DIRECTIVE_PAT));

static DIRECTIVE_START_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(&format!(r"\A(?:{DIRECTIVE_PAT})")));

static TAG_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::compile_regex(r"\A\s*([@\\])([A-Za-z][\w-]*)(\[[^\]]*\])?(?:\s|\z)"));

static ANNOTATION_RE: LazyLock<Regex> = LazyLock::new(|| {
    crate::compile_regex(r"\A((?:TODO|FIXME|XXX|HACK|OPTIMIZE|REVIEW|NOTE|BUG)(?:\([^)]*\))?:)(?:\s|\z)")
});

static TOOL_MARKER_RE: LazyLock<Regex> = LazyLock::new(|| {
    crate::compile_regex(
        r"\A\s*(?:NOLINTEND\b|clang-format on\b|fmt:\s*on\b|eslint-enable\b|prettier-ignore-end\b|--8<--|#?(?:end)?region\b|pragma: no cover\b|[a-z0-9]+:[a-z0-9]|\+build\b|eslint-env\b|jscs:|:nodoc:|:yields:|@flow\b|-\*-.*-\*-|vim?:\s|cspell:|spell-checker:|line\s+\S+:\d+\s*\z|(?:export|extern)\s+\w+\s*\z|(?:globals?|exported|jshint|jslint)\s+[\w:, ]+\z|(?:falls?\s?through|fallthrough)\.?\s*\z)",
    )
});

static WORDS_ALPHA_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"[A-Za-z]{2,}"));

/// Returns the UTF-8 byte offset of character `char_idx` in `text`, or the length of `text` past its last character.
pub(crate) fn byte_of_char(text: &str, char_idx: usize) -> usize {
    if char_idx == 0 {
        return 0;
    }
    text.char_indices().nth(char_idx).map_or(text.len(), |(byte, _)| byte)
}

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

/// Reports whether `text` starts with a tool marker such as `cspell:` or `eslint-enable`.
pub(crate) fn is_tool_marker(text: &str) -> bool {
    TOOL_MARKER_RE.is_match(text)
}

/// Reports whether `text` starts with a third-party linter directive.
pub(crate) fn directive_match_start(text: &str) -> bool {
    DIRECTIVE_START_RE.is_match(text)
}

/// Returns UTF-8 byte ranges of all third-party linter directives in `text`.
pub(crate) fn directive_find_ranges(text: &str) -> Vec<(usize, usize)> {
    DIRECTIVE_RE
        .captures_iter(text)
        .filter_map(|caps| {
            let whole = caps.get(0)?;
            let tail = caps.name("tail").map_or(0, |tail| tail.len());
            Some((whole.start(), whole.end() - tail))
        })
        .collect()
}

/// Returns the UTF-8 byte range of the first third-party linter directive in `text`.
pub(crate) fn directive_find_first(text: &str) -> Option<(usize, usize)> {
    let caps = DIRECTIVE_RE.captures(text)?;
    let whole = caps.get(0)?;
    let tail = caps.name("tail").map_or(0, |tail| tail.len());
    Some((whole.start(), whole.end() - tail))
}

/// Strips all third-party linter directives from `text`.
pub(crate) fn directive_strip_all(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut from = 0usize;
    for (start, end) in directive_find_ranges(text) {
        out.push_str(&text[from..start]);
        from = end;
    }
    out.push_str(&text[from..]);
    out
}

/// Matches a doc tag such as `@param` or `\brief` at the start of `text`.
pub(crate) fn match_tag(text: &str) -> Option<DocTag<'_>> {
    let caps = TAG_RE.captures(text)?;
    let sigil = caps.get(1)?.as_str().chars().next()?;
    let name = caps.get(2)?.as_str();
    let end = caps.get(3).or_else(|| caps.get(2))?.end();
    Some(DocTag { sigil, name, end })
}

/// Returns the kind of project label starting `text` and the text after it.
pub(crate) fn label_of<'a>(text: &'a str, tags: &Tags) -> Option<(TagKind, &'a str)> {
    let stripped = text.trim_start();
    for (label, kind) in &tags.labels {
        if let Some(after) = stripped.strip_prefix(label.as_str())
            && (after.is_empty() || after.starts_with(' ') || after.starts_with('\t'))
        {
            return Some((*kind, after.trim_start()));
        }
    }
    None
}

/// Returns the kind of tag starting `text` and the text after it.
pub(crate) fn tag_of<'a>(text: &'a str, tags: &Tags) -> Option<(TagKind, &'a str)> {
    if let Some(found) = label_of(text, tags) {
        return Some(found);
    }
    let stripped = text.trim_start();
    if let Some(caps) = ANNOTATION_RE.captures(stripped)
        && let Some(found) = caps.get(1)
    {
        return Some((TagKind::Paragraph, stripped[found.end()..].trim_start()));
    }
    let tag = match_tag(text)?;
    Some((tags.kind_of(tag.name)?, text[tag.end..].trim_start()))
}

/// Reports whether `text` holds at least three alphabetic words of two or more letters.
pub(crate) fn has_words(text: &str) -> bool {
    WORDS_ALPHA_RE.find_iter(text).count() >= 3
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn differences_give_the_new_line_of_each_edit() {
        let old = [(1, "a"), (2, "b"), (3, "c")];
        assert_eq!(differences(&old, &old), Vec::<usize>::new());
        assert_eq!(differences(&old, &[(1, "a"), (2, "x"), (3, "c")]), vec![2]);
        assert_eq!(differences(&old, &[(1, "a"), (2, "c"), (5, "d")]), vec![2, 5]);
        assert_eq!(differences(&old, &[]), vec![1]);
    }

    #[test]
    fn a_line_ends_at_a_line_feed_and_a_lone_carriage_return_stays() {
        for text in ["", "a", "a\n", "a\r\nb", "a\rb\nc", "a\r", "\n\n", "a\r\n\r\n"] {
            let (lines, starts) = lines_with_starts(text);
            assert_eq!(lines, text.lines().collect::<Vec<_>>(), "{text:?}");
            assert_eq!(lines.len(), starts.len());
            for (line, &start) in lines.iter().zip(&starts) {
                assert!(text[start..].starts_with(line), "{text:?}");
            }
        }
        assert_eq!(lines_with_starts("a\rb\nc"), (vec!["a\rb", "c"], vec![0, 4]));
        assert_eq!(lines_with_starts("a\r\nb"), (vec!["a", "b"], vec![0, 3]));
        assert_eq!(lines_with_starts(""), (vec![], vec![]));
    }

    #[test]
    fn tags_and_labels_parse_configured_markers() {
        let tags = Tags::new(["see", "Guide:"], ["contract", "cause:"]);
        assert_eq!(label_of("  Guide: docs/a.md", &tags), Some((TagKind::Line, "docs/a.md")));
        assert_eq!(label_of("  Cause: wrong case", &tags), None);
        assert_eq!(tag_of("  TODO(bob): fix it", &tags), Some((TagKind::Paragraph, "fix it")));
        assert_eq!(tag_of("  @see foo", &tags), Some((TagKind::Line, "foo")));
        assert_eq!(tag_of("  \\contract x", &tags), Some((TagKind::Paragraph, "x")));
        let tag = match_tag("  @param[in] x").map(|tag| (tag.sigil, tag.name, tag.end));
        assert_eq!(tag, Some(('@', "param", 12)));
    }

    #[test]
    fn char_column_counts_the_characters_before_a_byte_offset() {
        assert_eq!(char_column("a\u{e9}\u{20ac}b", 0), 1);
        assert_eq!(char_column("a\u{e9}\u{20ac}b", 3), 3);
        assert_eq!(char_column("a\u{e9}\u{20ac}b", 6), 4);
        assert_eq!(char_column("a\u{e9}\u{20ac}b", 7), 5);
        assert_eq!(char_column("a\u{e9}\u{20ac}b", 9), 7);
    }

    #[test]
    fn byte_of_char_counts_characters_and_stops_at_the_end() {
        assert_eq!(byte_of_char("aé b", 0), 0);
        assert_eq!(byte_of_char("aé b", 2), 3);
        assert_eq!(byte_of_char("aé b", 4), 5);
        assert_eq!(byte_of_char("aé b", 9), 5);
    }

    #[test]
    fn the_labels_are_tried_in_sorted_order_and_a_line_label_wins_a_tie() {
        let tags = Tags::new(["a: b:", "dup:"], ["a:", "dup:"]);
        assert_eq!(label_of("a: b: x", &tags), Some((TagKind::Paragraph, "b: x")));
        assert_eq!(label_of("a: y", &tags), Some((TagKind::Paragraph, "y")));
        assert_eq!(label_of("dup: z", &tags), Some((TagKind::Line, "z")));
    }

    #[test]
    fn directive_helpers_and_code_like_work() {
        assert!(directive_match_start("rubocop:disable Style/Foo -- reason"));
        assert!(directive_match_start("noqa: E501"));
        assert_eq!(directive_strip_all("x  # noqa: E501"), "x  # ");
        assert_eq!(directive_strip_all("rubocop:disable Style/Foo -- reason; noqa: E501"), " -- reason; ");
        assert_eq!(directive_find_first("noqa eslint-disable"), Some((0, 4)));
        assert_eq!(directive_find_first("prefix eslint-disable-next-line foo"), Some((7, 35)));
        assert_eq!(directive_find_first("rubocop:disable Style/Foo -- reason"), Some((0, 25)));
        assert_eq!(directive_find_first("rubocop:disable A   -- reason"), Some((0, 19)));
        assert_eq!(directive_find_ranges("rubocop:todo A -- r noqa: E501"), vec![(0, 14), (20, 30)]);
        assert_ne!(directive_find_ranges("pylint: disable=C0114"), Vec::new());
        assert!(is_code_like("fn foo() {"));
        assert!(!is_code_like("Mention `fn foo() {` in prose."));
        assert_eq!(blank_spans("a `bc` d"), "a      d");
    }
}
