// SPDX-License-Identifier: MIT
//! This module matches a text against a case-sensitive glob pattern.

/// Reports whether `text` matches the case-sensitive `glob`, which can contain `*`, `?` and `[...]`.
pub(crate) fn matches_glob(text: &str, glob: &str) -> bool {
    let text_chars: Vec<char> = text.chars().collect();
    let glob_chars: Vec<char> = glob.chars().collect();
    chars_match_glob(&text_chars, &glob_chars)
}

pub(crate) fn matches_any_glob(text: &str, globs: &[String]) -> bool {
    // Discovery calls this function for each file, so the globs share the two buffers.
    // With 20 globs, a separate call of `matches_glob` for each glob needs 7 times the time.
    let text_chars: Vec<char> = text.chars().collect();
    let mut glob_chars: Vec<char> = Vec::new();
    globs.iter().any(|glob| {
        glob_chars.clear();
        glob_chars.extend(glob.chars());
        chars_match_glob(&text_chars, &glob_chars)
    })
}

/// Reports whether `text_chars` match the case-sensitive glob `glob_chars`.
#[must_use]
fn chars_match_glob(text_chars: &[char], glob_chars: &[char]) -> bool {
    let (mut text_pos, mut glob_pos) = (0usize, 0usize);
    let mut last_star: Option<StarBacktrack> = None;

    while text_pos < text_chars.len() {
        let ch = text_chars[text_pos];
        let next_glob_pos = match glob_chars.get(glob_pos) {
            Some('*') => {
                last_star = Some(StarBacktrack { after_star: glob_pos + 1, consumed_end: text_pos });
                glob_pos += 1;
                continue;
            }
            Some('?') => Some(glob_pos + 1),
            Some('[') => match char_class_match(glob_chars, glob_pos, ch) {
                CharClassMatch::Matched { next_glob_pos } => Some(next_glob_pos),
                CharClassMatch::NotMatched => None,
                CharClassMatch::Unclosed => (ch == '[').then_some(glob_pos + 1),
            },
            Some(&literal) => (literal == ch).then_some(glob_pos + 1),
            None => None,
        };
        if let Some(next) = next_glob_pos {
            glob_pos = next;
            text_pos += 1;
        } else if let Some(star) = last_star.as_mut() {
            star.consumed_end += 1;
            text_pos = star.consumed_end;
            glob_pos = star.after_star;
        } else {
            return false;
        }
    }

    while glob_chars.get(glob_pos) == Some(&'*') {
        glob_pos += 1;
    }
    glob_pos == glob_chars.len()
}

/// After a mismatch, the match returns to the last `*`, and that `*` consumes one more character.
struct StarBacktrack {
    /// This is the position in the glob after the `*`.
    after_star: usize,
    /// This is the position in the text after the characters that the `*` has consumed.
    consumed_end: usize,
}

/// Each variant is a result of matching one character against a class `[...]`.
enum CharClassMatch {
    /// The class accepts the character, and `next_glob_pos` is the position after its `]`.
    Matched { next_glob_pos: usize },
    /// The class rejects the character.
    NotMatched,
    /// No `]` closes the class, so its `[` matches only a `[`, as in `fnmatch`.
    Unclosed,
}

fn char_class_match(glob_chars: &[char], class_start: usize, ch: char) -> CharClassMatch {
    let mut members_start = class_start + 1;
    let is_negated = glob_chars.get(members_start) == Some(&'!');
    if is_negated {
        members_start += 1;
    }
    // A `]` right after `[` or `[!` is a class member, as in `fnmatch`, so the search for the closing `]` skips it.
    let search_start = members_start + 1;
    let Some(closing_bracket) = glob_chars
        .get(search_start..)
        .and_then(|rest| rest.iter().position(|&glob_ch| glob_ch == ']'))
        .map(|offset| search_start + offset)
    else {
        return CharClassMatch::Unclosed;
    };
    let mut members = &glob_chars[members_start..closing_bracket];
    let mut is_member = false;
    loop {
        match members {
            [low, '-', high, rest @ ..] => {
                is_member |= (*low..=*high).contains(&ch);
                members = rest;
            }
            [member, rest @ ..] => {
                is_member |= *member == ch;
                members = rest;
            }
            [] => break,
        }
    }
    if is_member ^ is_negated {
        CharClassMatch::Matched { next_glob_pos: closing_bracket + 1 }
    } else {
        CharClassMatch::NotMatched
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_glob_handles_wildcards_and_character_classes() {
        assert!(matches_glob("a/b/c.rs", "*.rs"));
        assert!(matches_glob("a/b/c.rs", "a/*/c.rs"));
        assert!(!matches_glob("a/b/c.rs", "*.RS"));
        assert!(matches_glob("file1.py", "file[0-9].py"));
        assert!(!matches_glob("filea.py", "file[0-9].py"));
        assert!(matches_glob("filea.py", "file[!0-9].py"));
        assert!(matches_glob("a]b", "a[]]b"));
        assert!(matches_glob("a[b", "a[b"));
        assert!(matches_glob("a[", "a["));
        assert!(matches_glob("[!", "[!"));
        assert!(matches_glob("-", "[a-]"));
        assert!(!matches_glob("b", "[a-]"));
        assert!(matches_glob("src/.vscode/settings.json", "*/.vscode/*.json"));
        assert!(matches_glob("aab", "*a*b"));
        assert!(!matches_glob("aba", "*a*b"));
        assert!(matches_glob("x[y", "*[y"));
        assert!(matches_glob("abc", "*"));
        assert!(!matches_glob("", "?"));
    }

    #[test]
    fn matches_any_glob_accepts_a_text_that_one_glob_matches() {
        assert!(matches_any_glob("a/b.py", &["*.c".to_string(), "a/?.py".to_string()]));
        assert!(!matches_any_glob("a/b.py", &["*.c".to_string()]));
    }
}
