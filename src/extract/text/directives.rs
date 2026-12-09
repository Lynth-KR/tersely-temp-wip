// SPDX-License-Identifier: MIT
//! This module reads the third-party linter directives and tool markers in comment text.

use std::sync::LazyLock;

use regex::Regex;

/// This pattern matches a third-party linter directive.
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

static DIRECTIVE_RE: LazyLock<Regex> = LazyLock::new(|| crate::extract::compile_regex(DIRECTIVE_PAT));

static DIRECTIVE_START_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::extract::compile_regex(&format!(r"\A(?:{DIRECTIVE_PAT})")));

static TOOL_MARKER_RE: LazyLock<Regex> = LazyLock::new(|| {
    crate::extract::compile_regex(
        r"\A\s*(?:NOLINTEND\b|clang-format on\b|fmt:\s*on\b|eslint-enable\b|prettier-ignore-end\b|--8<--|#?(?:end)?region\b|pragma: no cover\b|[a-z0-9]+:[a-z0-9]|\+build\b|eslint-env\b|jscs:|:nodoc:|:yields:|@flow\b|-\*-.*-\*-|vim?:\s|cspell:|spell-checker:|line\s+\S+:\d+\s*\z|(?:export|extern)\s+\w+\s*\z|(?:globals?|exported|jshint|jslint)\s+[\w:, ]+\z|(?:falls?\s?through|fallthrough)\.?\s*\z)",
    )
});

/// Reports whether `text` starts with a tool marker such as `cspell:` or `eslint-enable`.
pub(crate) fn is_tool_marker(text: &str) -> bool {
    TOOL_MARKER_RE.is_match(text)
}

/// Reports whether `text` starts with a third-party linter directive.
pub(crate) fn directive_match_start(text: &str) -> bool {
    DIRECTIVE_START_RE.is_match(text)
}

/// Returns the byte range of a directive that `caps` matched, without the text that ends it and that it does not own.
fn directive_range(caps: &regex::Captures<'_>) -> Option<(usize, usize)> {
    let whole = caps.get(0)?;
    let tail = caps.name("tail").map_or(0, |tail| tail.len());
    Some((whole.start(), whole.end() - tail))
}

/// Returns UTF-8 byte ranges of all third-party linter directives in `text`.
pub(crate) fn directive_find_ranges(text: &str) -> Vec<(usize, usize)> {
    DIRECTIVE_RE.captures_iter(text).filter_map(|caps| directive_range(&caps)).collect()
}

/// Returns the UTF-8 byte range of the first third-party linter directive in `text`.
pub(crate) fn directive_find_first(text: &str) -> Option<(usize, usize)> {
    directive_range(&DIRECTIVE_RE.captures(text)?)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directive_helpers_work() {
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
    }
}
