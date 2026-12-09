// SPDX-License-Identifier: MIT
//! Compiles the block patterns and the token patterns, and masks the spans that they match in prose.

use fancy_regex::Regex as FancyRegex;
use regex::Regex;

/// Compiled ignore pattern backed by `regex::Regex` when possible and `fancy_regex::Regex` for lookaround.
#[derive(Clone, Debug)]
pub enum IgnorePattern {
    Plain(Regex),
    Fancy(FancyRegex),
}

impl IgnorePattern {
    pub(crate) fn compile(pattern: &str) -> Option<Self> {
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

/// Returns the compiled ignore patterns in the order of `patterns`, skipping invalid expressions.
#[must_use]
pub fn compile_ignore_patterns(patterns: &[String]) -> Vec<IgnorePattern> {
    patterns.iter().filter_map(|pattern| IgnorePattern::compile(pattern)).collect()
}

/// Returns the bytes of `text` with every character that starts inside one of the byte `spans` replaced by spaces.
/// A line feed stays.
/// The replacement keeps the byte length of the text, so an offset in the replaced text is an offset in `text`.
fn blank_bytes(text: &str, spans: &[(usize, usize)]) -> Vec<u8> {
    let mut out = text.as_bytes().to_vec();
    for &(start, end) in spans {
        let (from, to) = (text.ceil_char_boundary(start.min(text.len())), text.ceil_char_boundary(end.min(text.len())));
        if from >= to {
            continue;
        }
        for (at, ch) in text[from..to].char_indices() {
            if ch != '\n' {
                out[from + at..from + at + ch.len_utf8()].fill(b' ');
            }
        }
    }
    out
}

/// Returns the text of `bytes`, which holds ASCII in place of whole characters of `text`.
fn text_of_bytes(bytes: Vec<u8>, text: &str) -> String {
    String::from_utf8(bytes).unwrap_or_else(|_| text.to_string())
}

/// Replaces every character inside the byte `spans` with spaces of the same width, keeping newlines intact.
pub(crate) fn blank(text: &str, spans: &[(usize, usize)]) -> String {
    if spans.is_empty() {
        return text.to_string();
    }
    text_of_bytes(blank_bytes(text, spans), text)
}

/// Masks the matches of the token patterns, given as byte `spans`, using inline backtick placeholders where needed.
/// The mask has the byte length of the text.
pub(crate) fn mask(text: &str, spans: &[(usize, usize)]) -> String {
    if spans.is_empty() {
        return text.to_string();
    }
    let mut out = blank_bytes(text, spans);
    for &(start, end) in spans {
        let hi = end.min(text.len());
        let lo = start.min(hi);
        let (from, to) = (text.ceil_char_boundary(lo), text.ceil_char_boundary(hi));
        let covered = &text[from..to];
        let count = covered.chars().count();
        if count < 3
            || !text
                .get(hi..)
                .unwrap_or_default()
                .split('\n')
                .next()
                .unwrap_or_default()
                .chars()
                .any(|c| !c.is_whitespace())
        {
            continue;
        }
        for (step, (at, ch)) in covered.char_indices().enumerate() {
            let range = from + at..from + at + ch.len_utf8();
            out[range.clone()].fill(b'_');
            if step == 0 {
                out[range.start] = b'`';
            } else if step + 1 == count {
                out[range.end - 1] = b'`';
            }
        }
    }
    text_of_bytes(out, text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mask_uses_backtick_underscores_before_trailing_text() {
        assert_eq!(mask("Keep it, skip this, keep it.", &[(9, 18)]), "Keep it, `_______`, keep it.");
        assert_eq!(mask("Keep it, end", &[(9, 12)]), "Keep it,    ");
        assert_eq!(mask("ab rest", &[(0, 2)]), "   rest");
        assert_eq!(mask("\u{e9} \u{20ac}\u{20ac}\u{20ac} end", &[(3, 12)]), "\u{e9} `_______` end");
        assert_eq!(blank("\u{e9}\u{20ac}\ne", &[(0, 5)]), "     \ne");
    }

    #[test]
    fn overlapping_spans_apply_one_after_the_other() {
        assert_eq!(mask("ab cdefgh ij", &[(3, 9), (5, 8)]), "ab `_`_`` ij");
        assert_eq!(blank("abcdef\ngh", &[(1, 4), (3, 8)]), "a     \n h");
    }

    #[test]
    fn compile_ignore_patterns_prefers_plain_regex_and_skips_invalid_ones() {
        let patterns = vec![r"\bHiGHS\b".to_string(), r"(?<=@contract )\w+:?".to_string(), "[unclosed".to_string()];
        let compiled = compile_ignore_patterns(&patterns);
        assert_eq!(compiled.len(), 2);
        assert!(matches!(compiled[0], IgnorePattern::Plain(_)));
        assert!(matches!(compiled[1], IgnorePattern::Fancy(_)));
    }
}
