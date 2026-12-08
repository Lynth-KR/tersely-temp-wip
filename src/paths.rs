// SPDX-License-Identifier: MIT
//! Matches path globs, maps extensions, and normalizes paths.

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

/// Matches `text` against a case-sensitive glob pattern (`*`, `?`, and `[...]`).
pub(crate) fn fnmatchcase(text: &str, pattern: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    let glob: Vec<char> = pattern.chars().collect();
    let (mut text_idx, mut pat_idx) = (0usize, 0usize);
    let mut star_pat_idx: Option<usize> = None;
    let mut star_text_idx = 0usize;

    while text_idx < chars.len() {
        if pat_idx < glob.len() && glob[pat_idx] == '*' {
            star_pat_idx = Some(pat_idx);
            star_text_idx = text_idx;
            pat_idx += 1;
        } else if pat_idx < glob.len() && glob[pat_idx] == '?' {
            pat_idx += 1;
            text_idx += 1;
        } else if pat_idx < glob.len() && glob[pat_idx] == '[' {
            if let Some((matched, next_pat_idx)) = match_char_class(&glob, pat_idx, chars[text_idx]) {
                if matched {
                    pat_idx = next_pat_idx;
                    text_idx += 1;
                } else if let Some(saved_pat_idx) = star_pat_idx {
                    star_text_idx += 1;
                    text_idx = star_text_idx;
                    pat_idx = saved_pat_idx + 1;
                } else {
                    return false;
                }
            } else if glob[pat_idx] == chars[text_idx] {
                pat_idx += 1;
                text_idx += 1;
            } else if let Some(saved_pat_idx) = star_pat_idx {
                star_text_idx += 1;
                text_idx = star_text_idx;
                pat_idx = saved_pat_idx + 1;
            } else {
                return false;
            }
        } else if pat_idx < glob.len() && glob[pat_idx] == chars[text_idx] {
            pat_idx += 1;
            text_idx += 1;
        } else if let Some(saved_pat_idx) = star_pat_idx {
            star_text_idx += 1;
            text_idx = star_text_idx;
            pat_idx = saved_pat_idx + 1;
        } else {
            return false;
        }
    }

    while pat_idx < glob.len() && glob[pat_idx] == '*' {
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

/// Reports whether `path` matches any glob pattern in `patterns`.
pub(crate) fn matches(path: &str, patterns: &[String]) -> bool {
    patterns.iter().any(|pat| fnmatchcase(path, pat))
}

/// Maps the extension of `path` using `extensions` when present.
pub(crate) fn kind_path(path: &str, extensions: &BTreeMap<String, String>) -> String {
    if extensions.is_empty() {
        return path.to_string();
    }
    if let Some((stem, suffix)) = path.rsplit_once('.')
        && !suffix.contains('/')
        && let Some(mapped) = extensions.get(suffix)
    {
        return format!("{stem}.{mapped}");
    }
    path.to_string()
}

/// Resolves symlinks on the longest existing prefix of `path` and normalizes remaining components.
pub(crate) fn resolve_path(path: &Path) -> PathBuf {
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir().map_or_else(|_| path.to_path_buf(), |cwd| cwd.join(path))
    };
    let clean = clean_path(&abs);
    if let Ok(canon) = std::fs::canonicalize(&clean) {
        return canon;
    }
    let mut rest: Vec<std::ffi::OsString> = Vec::new();
    let mut cur = clean.as_path();
    loop {
        if let Ok(canon) = std::fs::canonicalize(cur) {
            let mut out = canon;
            for part in rest.iter().rev() {
                out.push(part);
            }
            return clean_path(&out);
        }
        let Some(name) = cur.file_name() else {
            return clean;
        };
        rest.push(name.to_os_string());
        let Some(parent) = cur.parent() else {
            return clean;
        };
        cur = parent;
    }
}

/// Normalizes `.` and `..` components without filesystem calls.
pub(crate) fn clean_path(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                if matches!(out.components().next_back(), Some(Component::Normal(_))) {
                    out.pop();
                } else if !out.has_root() {
                    out.push(comp.as_os_str());
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// Returns `target` relative to `base` using `/` separators.
pub(crate) fn relative_posix(target: &Path, base: &Path) -> String {
    let target_abs = if target.is_absolute() {
        clean_path(target)
    } else {
        clean_path(&std::env::current_dir().unwrap_or_default().join(target))
    };
    let base_abs = if base.is_absolute() {
        clean_path(base)
    } else {
        clean_path(&std::env::current_dir().unwrap_or_default().join(base))
    };

    let t_comps: Vec<Component<'_>> = target_abs.components().collect();
    let b_comps: Vec<Component<'_>> = base_abs.components().collect();
    let common = t_comps.iter().zip(b_comps.iter()).take_while(|(a, b)| a == b).count();
    if common == 0 && (target_abs.has_root() != base_abs.has_root()) {
        return target_abs.to_string_lossy().replace('\\', "/");
    }
    let mut parts: Vec<String> = Vec::new();
    for comp in &b_comps[common..] {
        if !matches!(comp, Component::RootDir | Component::CurDir) {
            parts.push("..".to_string());
        }
    }
    for comp in &t_comps[common..] {
        let s = comp.as_os_str().to_string_lossy();
        if !s.is_empty() && s != "/" && s != "\\" {
            parts.push(s.into_owned());
        }
    }
    if parts.is_empty() { ".".to_string() } else { parts.join("/") }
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
    }

    #[test]
    fn kind_path_maps_only_final_extension() {
        let mut ext = BTreeMap::new();
        ext.insert("inc".to_string(), "cpp".to_string());
        assert_eq!(kind_path("include/foo.inc", &ext), "include/foo.cpp");
        assert_eq!(kind_path("dir.inc/foo", &ext), "dir.inc/foo");
        assert_eq!(kind_path("foo.rs", &ext), "foo.rs");
    }
}
