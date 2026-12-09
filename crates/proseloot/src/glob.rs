// SPDX-License-Identifier: MIT
//! Matches a text against a case-sensitive glob pattern.

/// Matches `text` against a case-sensitive glob pattern (`*`, `?`, and `[...]`).
pub(crate) fn fnmatchcase(text: &str, pattern: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    let glob: Vec<char> = pattern.chars().collect();
    glob_matches(&chars, &glob)
}

/// Matches `chars` against the pattern `glob`, backtracking to the last `*` when a character does not fit.
#[must_use]
pub fn glob_matches(chars: &[char], glob: &[char]) -> bool {
    let (mut text_idx, mut pat_idx) = (0usize, 0usize);
    // The pattern index after the last `*`, and the text index that the star has consumed up to.
    let mut star: Option<(usize, usize)> = None;

    while text_idx < chars.len() {
        let ch = chars[text_idx];
        let next_pat_idx = match glob.get(pat_idx) {
            Some('*') => {
                star = Some((pat_idx + 1, text_idx));
                pat_idx += 1;
                continue;
            }
            Some('?') => Some(pat_idx + 1),
            Some('[') => match match_char_class(glob, pat_idx, ch) {
                Some((true, next)) => Some(next),
                Some((false, _)) => None,
                None => (ch == '[').then_some(pat_idx + 1),
            },
            Some(&literal) => (literal == ch).then_some(pat_idx + 1),
            None => None,
        };
        if let Some(next) = next_pat_idx {
            pat_idx = next;
            text_idx += 1;
        } else if let Some((after_star, consumed)) = star.as_mut() {
            *consumed += 1;
            text_idx = *consumed;
            pat_idx = *after_star;
        } else {
            return false;
        }
    }

    while glob.get(pat_idx) == Some(&'*') {
        pat_idx += 1;
    }
    pat_idx == glob.len()
}

fn match_char_class(pat: &[char], start: usize, ch: char) -> Option<(bool, usize)> {
    let mut j = start + 1;
    if j >= pat.len() {
        return None;
    }
    let negate = if pat[j] == '!' {
        j += 1;
        true
    } else {
        false
    };
    let content_start = j;
    if j < pat.len() && pat[j] == ']' {
        j += 1;
    }
    while j < pat.len() && pat[j] != ']' {
        j += 1;
    }
    if j >= pat.len() {
        return None;
    }
    let content = &pat[content_start..j];
    let mut k = 0usize;
    let mut hit = false;
    while k < content.len() {
        if k + 2 < content.len() && content[k + 1] == '-' {
            if content[k] <= ch && ch <= content[k + 2] {
                hit = true;
            }
            k += 3;
        } else {
            if content[k] == ch {
                hit = true;
            }
            k += 1;
        }
    }
    Some((hit ^ negate, j + 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fnmatchcase_handles_wildcards_and_character_classes() {
        assert!(fnmatchcase("a/b/c.rs", "*.rs"));
        assert!(fnmatchcase("a/b/c.rs", "a/*/c.rs"));
        assert!(!fnmatchcase("a/b/c.rs", "*.RS"));
        assert!(fnmatchcase("file1.py", "file[0-9].py"));
        assert!(!fnmatchcase("filea.py", "file[0-9].py"));
        assert!(fnmatchcase("filea.py", "file[!0-9].py"));
        assert!(fnmatchcase("a]b", "a[]]b"));
        assert!(fnmatchcase("a[b", "a[b"));
        assert!(fnmatchcase("src/.vscode/settings.json", "*/.vscode/*.json"));
        assert!(fnmatchcase("aab", "*a*b"));
        assert!(!fnmatchcase("aba", "*a*b"));
        assert!(fnmatchcase("x[y", "*[y"));
        assert!(fnmatchcase("abc", "*"));
        assert!(!fnmatchcase("", "?"));
    }
}
