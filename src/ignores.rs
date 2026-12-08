// SPDX-License-Identifier: MIT
//! Compiles `block-ignores` and `token-ignores` patterns and masks matched spans in prose.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, RwLock};

use fancy_regex::Regex as FancyRegex;
use regex::Regex;

/// Compiled ignore pattern backed by `regex::Regex` when possible and `fancy_regex::Regex` for lookaround.
pub(crate) enum IgnorePattern {
    Plain(Regex),
    Fancy(FancyRegex),
}

impl IgnorePattern {
    fn compile(pattern: &str) -> Option<Self> {
        Regex::new(pattern).ok().map(Self::Plain).or_else(|| FancyRegex::new(pattern).ok().map(Self::Fancy))
    }

    /// Appends UTF-8 `(start, end)` byte ranges of every match in `text` to `out`.
    pub(crate) fn find_ranges(&self, text: &str, out: &mut Vec<(usize, usize)>) {
        match self {
            Self::Plain(re) => out.extend(re.find_iter(text).map(|m| (m.start(), m.end()))),
            Self::Fancy(re) => out.extend(re.find_iter(text).flatten().map(|m| (m.start(), m.end()))),
        }
    }
}

static IGNORE_CACHE: LazyLock<RwLock<HashMap<String, Option<Arc<IgnorePattern>>>>> =
    LazyLock::new(|| RwLock::new(HashMap::new()));

/// Returns the cached compiled `pattern`, or `None` when it is not a valid expression.
fn compiled(pattern: &str) -> Option<Arc<IgnorePattern>> {
    let cache = &*IGNORE_CACHE;
    if let Ok(guard) = cache.read()
        && let Some(entry) = guard.get(pattern)
    {
        return entry.clone();
    }
    let entry = IgnorePattern::compile(pattern).map(Arc::new);
    match cache.write() {
        Ok(mut guard) => guard.entry(pattern.to_string()).or_insert(entry).clone(),
        Err(_) => entry,
    }
}

/// Returns cached compiled ignore patterns in the order of `patterns`, skipping invalid expressions.
pub(crate) fn compile_ignore_patterns(patterns: &[String]) -> Vec<Arc<IgnorePattern>> {
    patterns.iter().filter_map(|pattern| compiled(pattern)).collect()
}

/// Replaces each character that starts inside one of the byte `spans` of `text` with a space, but not a line feed.
fn blank_characters(text: &str, spans: &[(usize, usize)]) -> Vec<(usize, char)> {
    text.char_indices()
        .map(|(at, ch)| {
            let inside = spans.iter().any(|&(start, end)| start <= at && at < end);
            (at, if inside && ch != '\n' { ' ' } else { ch })
        })
        .collect()
}

/// Replaces every character inside the byte `spans` with a space, keeping newlines intact.
pub(crate) fn blank(text: &str, spans: &[(usize, usize)]) -> String {
    if spans.is_empty() {
        return text.to_string();
    }
    blank_characters(text, spans).into_iter().map(|(_, ch)| ch).collect()
}

/// Masks matches from `token-ignores` given as byte `spans`, using inline backtick placeholders where needed.
pub(crate) fn mask(text: &str, spans: &[(usize, usize)]) -> String {
    if spans.is_empty() {
        return text.to_string();
    }
    let mut chars = blank_characters(text, spans);
    for &(start, end) in spans {
        let hi = end.min(text.len());
        let lo = start.min(hi);
        let (first, last) = (chars.partition_point(|&(at, _)| at < lo), chars.partition_point(|&(at, _)| at < hi));
        if last - first >= 3 {
            let line = text[hi..].split('\n').next().unwrap_or_default();
            if line.chars().any(|c| !c.is_whitespace()) {
                chars[first].1 = '`';
                for (_, ch) in &mut chars[first + 1..last - 1] {
                    *ch = '_';
                }
                chars[last - 1].1 = '`';
            }
        }
    }
    chars.into_iter().map(|(_, ch)| ch).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mask_uses_backtick_underscores_before_trailing_text() {
        assert_eq!(mask("Keep it, skip this, keep it.", &[(9, 18)]), "Keep it, `_______`, keep it.");
        assert_eq!(mask("Keep it, end", &[(9, 12)]), "Keep it,    ");
        assert_eq!(mask("ab rest", &[(0, 2)]), "   rest");
        assert_eq!(mask("\u{e9} \u{20ac}\u{20ac}\u{20ac} end", &[(3, 12)]), "\u{e9} `_` end");
        assert_eq!(blank("\u{e9}\u{20ac}\ne", &[(0, 5)]), "  \ne");
    }

    #[test]
    fn compile_ignore_patterns_caches_and_prefers_plain_regex() {
        let patterns = vec![r"\bHiGHS\b".to_string(), r"(?<=@contract )\w+:?".to_string(), "[unclosed".to_string()];
        let first = compile_ignore_patterns(&patterns);
        let second = compile_ignore_patterns(&patterns);
        assert_eq!(first.len(), 2);
        assert_eq!(second.len(), 2);
        assert!(Arc::ptr_eq(&first[0], &second[0]));
        assert!(Arc::ptr_eq(&first[1], &second[1]));
        assert!(matches!(*first[0], IgnorePattern::Plain(_)));
        assert!(matches!(*first[1], IgnorePattern::Fancy(_)));
    }
}
