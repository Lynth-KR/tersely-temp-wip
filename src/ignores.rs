// SPDX-License-Identifier: MIT
//! Compiles `block-ignores` and `token-ignores` patterns and masks matched spans in prose.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock, RwLock};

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

fn ignore_cache() -> &'static RwLock<HashMap<String, Option<Arc<IgnorePattern>>>> {
    static CACHE: OnceLock<RwLock<HashMap<String, Option<Arc<IgnorePattern>>>>> = OnceLock::new();
    CACHE.get_or_init(|| RwLock::new(HashMap::new()))
}

/// Returns cached compiled ignore patterns in the order of `patterns`, skipping invalid expressions.
pub(crate) fn compile_ignore_patterns(patterns: &[String]) -> Vec<Arc<IgnorePattern>> {
    if patterns.is_empty() {
        return Vec::new();
    }
    let cache = ignore_cache();
    if let Ok(guard) = cache.read()
        && patterns.iter().all(|pat| guard.contains_key(pat))
    {
        return patterns.iter().filter_map(|pat| guard.get(pat).and_then(Clone::clone)).collect();
    }

    let mut missing = Vec::new();
    if let Ok(guard) = cache.read() {
        for pat in patterns {
            if !guard.contains_key(pat) && !missing.contains(pat) {
                missing.push(pat.clone());
            }
        }
    }
    if !missing.is_empty() {
        let compiled: Vec<(String, Option<Arc<IgnorePattern>>)> = missing
            .into_iter()
            .map(|pat| {
                let entry = IgnorePattern::compile(&pat).map(Arc::new);
                (pat, entry)
            })
            .collect();
        if let Ok(mut guard) = cache.write() {
            for (pat, entry) in compiled {
                guard.entry(pat).or_insert(entry);
            }
        }
    }
    if let Ok(guard) = cache.read() {
        patterns.iter().filter_map(|pat| guard.get(pat).and_then(Clone::clone)).collect()
    } else {
        patterns.iter().filter_map(|pat| IgnorePattern::compile(pat).map(Arc::new)).collect()
    }
}

/// Replaces every character inside `spans` with a space, keeping newlines intact.
pub(crate) fn blank(text: &str, spans: &[(usize, usize)]) -> String {
    if spans.is_empty() {
        return text.to_string();
    }
    let mut chars: Vec<char> = text.chars().collect();
    let total = chars.len();
    for &(start, end) in spans {
        let hi = end.min(total);
        let lo = start.min(hi);
        for ch in &mut chars[lo..hi] {
            if *ch != '\n' {
                *ch = ' ';
            }
        }
    }
    chars.into_iter().collect()
}

/// Masks matches from `token-ignores` given as character `spans`, using inline backtick placeholders where needed.
pub(crate) fn mask(text: &str, spans: &[(usize, usize)]) -> String {
    if spans.is_empty() {
        return text.to_string();
    }
    let orig: Vec<char> = text.chars().collect();
    let mut chars: Vec<char> = blank(text, spans).chars().collect();
    for &(start, end) in spans {
        let hi = end.min(orig.len());
        let lo = start.min(hi);
        if hi - lo >= 3 {
            let rest = &orig[hi..];
            let line_len = rest.iter().position(|&c| c == '\n').unwrap_or(rest.len());
            if rest[..line_len].iter().any(|c| !c.is_whitespace()) {
                chars[lo] = '`';
                for ch in &mut chars[lo + 1..hi - 1] {
                    *ch = '_';
                }
                chars[hi - 1] = '`';
            }
        }
    }
    chars.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mask_uses_backtick_underscores_before_trailing_text() {
        assert_eq!(mask("Keep it, skip this, keep it.", &[(9, 18)]), "Keep it, `_______`, keep it.");
        assert_eq!(mask("Keep it, end", &[(9, 12)]), "Keep it,    ");
        assert_eq!(mask("ab rest", &[(0, 2)]), "   rest");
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
