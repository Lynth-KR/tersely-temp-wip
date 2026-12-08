// SPDX-License-Identifier: MIT
//! Shared comment-marker constants, inline code span masking, tags, and directive helpers.

use std::borrow::Cow;
use std::collections::HashSet;
use std::sync::OnceLock;

use fancy_regex::Regex as FancyRegex;
use regex::Regex;

/// Comment markers that introduce doc comments.
pub(crate) const DOC_MARKERS: &[&str] = &["///", "//!", "/**", "/*!", "\"\"\""];

/// Comment markers that open a block comment.
pub(crate) const BLOCK_MARKERS: &[&str] = &["\"\"\"", "/*", "/**", "/*!", "--[[", "<!--"];

/// Comment markers that start a comment line as a standalone token.
pub(crate) const MARKERS: &[&str] =
    &["//", "///", "//!", "#", "--", "---", "*", "/*", "/**", "/*!", "--[[", "<!--", "\"\"\"", ";", ";;", "%"];

/// Project tags and labels read across all comment formats and Markdown.
#[derive(Clone, Debug, Default)]
pub(crate) struct Tags {
    pub(crate) line: HashSet<String>,
    pub(crate) paragraph: HashSet<String>,
}

fn license_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"SPDX-License-Identifier:|SPDX-FileCopyrightText:|REUSE-Ignore(Start|End)"))
}

fn span_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"`[^`]*`"))
}

fn code_like_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        crate::compile_regex(
            r"[{}]\s*\z|\)\s*;\s*\z|\A\s*(?:fn|pub fn|def|let mut|#include|from \S+ import)\s|\A\s*import \w+\z",
        )
    })
}

fn list_item_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"\A\s*(?:[-*]|\d+\.)\s"))
}

/// Matches whitespace-delimited words or unsplit backtick code spans.
pub(crate) fn unit_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"(?:[^\s`]|`[^`]*`?)+"))
}

const DIRECTIVE_PLAIN_PAT: &str = concat!(
    r"\bnoqa(?::\s*[A-Z]+[0-9]+(?:[\s,]+[A-Z]+[0-9]+)*)?",
    r"|\btype:\s*ignore(?:\[[^\]]*\])?|\bpyright:\s*ignore(?:\[[^\]]*\])?",
    r"|\bNOLINT(?:NEXTLINE|BEGIN)?(?:\([^)]*\))?",
    r"|\beslint-disable(?:-next-line|-line)?(?:\s+[\w@/-]+(?:\s*,\s*[\w@/-]+)*)?",
    r"|@ts-(?:ignore|expect-error|nocheck)|\bprettier-ignore|\bclang-format off|\bfmt:\s*(?:off|skip)",
    r"|\bshellcheck disable=[\w,]+|\bhadolint ignore=[\w,]+|\bsvelte-ignore(?:\s+[\w-]+)?",
    r"|\bpylint:\s*disable(?:-next)?=[\w,-]+|\bnolint(?::[\w,-]+)?|\blint:(?:ignore|file-ignore)\s+\S+",
    r"|#nosec\b(?:\s+G\d+(?:,G\d+)*)?",
    r"|\b(?:istanbul|c8)\s+ignore(?:\s+(?:next|else|if|file|start|stop))?",
    r"|\bswiftlint:disable(?::\w+)?(?:\s+[\w ]+)?",
    r"|\bnoinspection\s+\w+|\bdeno-lint-ignore(?:-file)?(?:\s+[\w-]+)*|\bbiome-ignore\s+\S+",
);

const DIRECTIVE_PAT: &str = concat!(
    r"\bnoqa(?::\s*[A-Z]+[0-9]+(?:[\s,]+[A-Z]+[0-9]+)*)?",
    r"|\btype:\s*ignore(?:\[[^\]]*\])?|\bpyright:\s*ignore(?:\[[^\]]*\])?",
    r"|\bNOLINT(?:NEXTLINE|BEGIN)?(?:\([^)]*\))?",
    r"|\beslint-disable(?:-next-line|-line)?(?:\s+[\w@/-]+(?:\s*,\s*[\w@/-]+)*)?",
    r"|@ts-(?:ignore|expect-error|nocheck)|\bprettier-ignore|\bclang-format off|\bfmt:\s*(?:off|skip)",
    r"|\bshellcheck disable=[\w,]+|\bhadolint ignore=[\w,]+|\bsvelte-ignore(?:\s+[\w-]+)?",
    r"|\bpylint:\s*disable(?:-next)?=[\w,-]+|\bnolint(?::[\w,-]+)?|\blint:(?:ignore|file-ignore)\s+\S+",
    r"|#nosec\b(?:\s+G\d+(?:,G\d+)*)?|\brubocop:(?:disable|todo)\s+[\w/,\s]+?(?=\s--|$)",
    r"|\b(?:istanbul|c8)\s+ignore(?:\s+(?:next|else|if|file|start|stop))?",
    r"|\bswiftlint:disable(?::\w+)?(?:\s+[\w ]+)?",
    r"|\bnoinspection\s+\w+|\bdeno-lint-ignore(?:-file)?(?:\s+[\w-]+)*|\bbiome-ignore\s+\S+",
);

fn directive_plain_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(DIRECTIVE_PLAIN_PAT))
}

fn directive_plain_start_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(&format!(r"\A(?:{DIRECTIVE_PLAIN_PAT})")))
}

fn directive_fancy_re() -> &'static FancyRegex {
    static RE: OnceLock<FancyRegex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_fancy_regex(DIRECTIVE_PAT))
}

fn directive_fancy_start_re() -> &'static FancyRegex {
    static RE: OnceLock<FancyRegex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_fancy_regex(&format!(r"\A(?:{DIRECTIVE_PAT})")))
}

fn tag_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"\A\s*([@\\])([A-Za-z][\w-]*)(\[[^\]]*\])?(?:\s|\z)"))
}

fn annotation_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        crate::compile_regex(r"\A((?:TODO|FIXME|XXX|HACK|OPTIMIZE|REVIEW|NOTE|BUG)(?:\([^)]*\))?:)(?:\s|\z)")
    })
}

fn tool_marker_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        crate::compile_regex(
            r"\A\s*(?:NOLINTEND\b|clang-format on\b|fmt:\s*on\b|eslint-enable\b|prettier-ignore-end\b|--8<--|#?(?:end)?region\b|pragma: no cover\b|[a-z0-9]+:[a-z0-9]|\+build\b|eslint-env\b|jscs:|:nodoc:|:yields:|@flow\b|-\*-.*-\*-|vim?:\s|cspell:|spell-checker:|line\s+\S+:\d+\s*\z|(?:export|extern)\s+\w+\s*\z|(?:globals?|exported|jshint|jslint)\s+[\w:, ]+\z|(?:falls?\s?through|fallthrough)\.?\s*\z)",
        )
    })
}

fn words_alpha_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"[A-Za-z]{2,}"))
}

/// Returns UTF-8 byte `(start, end)` ranges of inline backtick spans in `text`.
pub(crate) fn span_ranges(text: &str) -> Vec<(usize, usize)> {
    span_re().find_iter(text).map(|m| (m.start(), m.end())).collect()
}

/// Replaces inline backtick spans in `text` with spaces of matching character length.
pub(crate) fn blank_spans(text: &str) -> String {
    span_re().replace_all(text, |caps: &regex::Captures<'_>| " ".repeat(caps[0].chars().count())).into_owned()
}

/// Replaces inline backtick spans in `text` with ` CODE ` placeholders.
pub(crate) fn replace_spans_with_code(text: &str) -> Cow<'_, str> {
    span_re().replace_all(text, " CODE ")
}

/// Reports whether `text` contains a REUSE license or copyright marker.
pub(crate) fn is_license(text: &str) -> bool {
    license_re().is_match(text)
}

/// Reports whether `text` matches a commented-out code line outside backtick spans.
pub(crate) fn is_code_like(text: &str) -> bool {
    let clean = replace_spans_with_code(text);
    code_like_re().is_match(&clean)
}

/// Reports whether `text` opens with a bullet or numbered list marker.
pub(crate) fn is_list_item(text: &str) -> bool {
    list_item_re().is_match(text)
}

/// Reports whether `text` starts with a tool marker such as `cspell:` or `eslint-enable`.
pub(crate) fn is_tool_marker(text: &str) -> bool {
    tool_marker_re().is_match(text)
}

/// Reports whether `text` starts with a third-party linter directive.
pub(crate) fn directive_match_start(text: &str) -> bool {
    if text.starts_with("rubocop:") {
        directive_fancy_start_re().is_match(text).unwrap_or(false)
    } else {
        directive_plain_start_re().is_match(text)
    }
}

/// Strips all third-party linter directives from `text`.
pub(crate) fn directive_strip_all(text: &str) -> String {
    if text.contains("rubocop:") {
        directive_fancy_re().replace_all(text, "").into_owned()
    } else {
        directive_plain_re().replace_all(text, "").into_owned()
    }
}

/// Strips the first third-party linter directive from `text`.
pub(crate) fn directive_strip_first(text: &str) -> String {
    if text.contains("rubocop:") {
        directive_fancy_re().replace(text, "").into_owned()
    } else {
        directive_plain_re().replace(text, "").into_owned()
    }
}

/// Returns UTF-8 byte ranges of all third-party linter directives in `text`.
pub(crate) fn directive_find_ranges(text: &str) -> Vec<(usize, usize)> {
    if text.contains("rubocop:") {
        directive_fancy_re().find_iter(text).flatten().map(|m| (m.start(), m.end())).collect()
    } else {
        directive_plain_re().find_iter(text).map(|m| (m.start(), m.end())).collect()
    }
}

/// Returns the UTF-8 byte range of the first third-party linter directive in `text`.
pub(crate) fn directive_find_first(text: &str) -> Option<(usize, usize)> {
    if text.contains("rubocop:") {
        directive_fancy_re().find(text).ok().flatten().map(|m| (m.start(), m.end()))
    } else {
        directive_plain_re().find(text).map(|m| (m.start(), m.end()))
    }
}

/// Matches a doc tag such as `@param` or `\brief` and returns `(prefix_char, name, byte_end)`.
pub(crate) fn match_tag(text: &str) -> Option<(char, String, usize)> {
    let caps = tag_re().captures(text)?;
    let prefix = caps.get(1)?.as_str().chars().next()?;
    let name = caps.get(2)?.as_str().to_string();
    let end = caps.get(3).or_else(|| caps.get(2))?.end();
    Some((prefix, name, end))
}

/// Returns the kind of project label (`"line"` or `"paragraph"`) starting `text` and the text after it.
pub(crate) fn label_of<'a>(text: &'a str, tags: &Tags) -> (Option<&'static str>, &'a str) {
    let stripped = text.trim_start();
    let mut labels: Vec<&str> =
        tags.line.iter().chain(tags.paragraph.iter()).map(String::as_str).filter(|tag| tag.ends_with(':')).collect();
    labels.sort_unstable();
    labels.dedup();
    for label in labels {
        if let Some(after) = stripped.strip_prefix(label)
            && (after.is_empty() || after.starts_with(' ') || after.starts_with('\t'))
        {
            let kind = if tags.line.contains(label) { "line" } else { "paragraph" };
            return (Some(kind), after.trim_start());
        }
    }
    (None, text)
}

/// Returns the kind of tag (`"line"` or `"paragraph"`) starting `text` and the text after it.
pub(crate) fn tag_of<'a>(text: &'a str, tags: &Tags) -> (Option<&'static str>, &'a str) {
    let (kind, rest) = label_of(text, tags);
    if kind.is_some() {
        return (kind, rest);
    }
    let stripped = text.trim_start();
    if let Some(caps) = annotation_re().captures(stripped)
        && let Some(found) = caps.get(1)
    {
        return (Some("paragraph"), stripped[found.end()..].trim_start());
    }
    let Some((_, name, end)) = match_tag(text) else {
        return (None, text);
    };
    if tags.line.contains(&name) {
        (Some("line"), text[end..].trim_start())
    } else if tags.paragraph.contains(&name) {
        (Some("paragraph"), text[end..].trim_start())
    } else {
        (None, text)
    }
}

/// Reports whether `text` holds at least three alphabetic words of two or more letters.
pub(crate) fn has_words(text: &str) -> bool {
    words_alpha_re().find_iter(text).count() >= 3
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_and_labels_parse_configured_markers() {
        let tags = Tags {
            line: HashSet::from(["see".to_string(), "Guide:".to_string()]),
            paragraph: HashSet::from(["contract".to_string(), "cause:".to_string()]),
        };
        assert_eq!(label_of("  Guide: docs/a.md", &tags), (Some("line"), "docs/a.md"));
        assert_eq!(label_of("  Cause: wrong case", &tags), (None, "  Cause: wrong case"));
        assert_eq!(tag_of("  TODO(bob): fix it", &tags), (Some("paragraph"), "fix it"));
        assert_eq!(tag_of("  @see foo", &tags), (Some("line"), "foo"));
        assert_eq!(tag_of("  \\contract x", &tags), (Some("paragraph"), "x"));
        assert_eq!(match_tag("  @param[in] x"), Some(('@', "param".to_string(), 12)));
    }

    #[test]
    fn directive_helpers_and_code_like_work() {
        assert!(directive_match_start("rubocop:disable Style/Foo -- reason"));
        assert!(directive_match_start("noqa: E501"));
        assert_eq!(directive_strip_all("x  # noqa: E501"), "x  # ");
        assert_eq!(directive_strip_all("rubocop:disable Style/Foo -- reason; noqa: E501"), " -- reason; ");
        assert_eq!(directive_strip_first("noqa eslint-disable"), " eslint-disable");
        assert_eq!(directive_find_first("prefix eslint-disable-next-line foo"), Some((7, 35)));
        assert_eq!(directive_find_first("rubocop:disable Style/Foo -- reason"), Some((0, 25)));
        assert_ne!(directive_find_ranges("pylint: disable=C0114"), Vec::new());
        assert!(is_code_like("fn foo() {"));
        assert!(!is_code_like("Mention `fn foo() {` in prose."));
        assert_eq!(blank_spans("a `bc` d"), "a      d");
    }
}
