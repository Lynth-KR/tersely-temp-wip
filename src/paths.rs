// SPDX-License-Identifier: MIT
//! Matches path globs, maps extensions, and normalizes paths.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

use crate::extract::glob_matches;

/// Reports whether `path` matches any glob pattern in `patterns`.
pub(crate) fn matches(path: &str, patterns: &[String]) -> bool {
    let chars: Vec<char> = path.chars().collect();
    let mut glob: Vec<char> = Vec::new();
    patterns.iter().any(|pattern| {
        glob.clear();
        glob.extend(pattern.chars());
        glob_matches(&chars, &glob)
    })
}

/// Maps the extension of `path` using `extensions` when present.
pub(crate) fn kind_path<'a>(path: &'a str, extensions: &BTreeMap<String, String>) -> Cow<'a, str> {
    if let Some((stem, suffix)) = path.rsplit_once('.')
        && !suffix.contains('/')
        && let Some(mapped) = extensions.get(suffix)
    {
        return Cow::Owned(format!("{stem}.{mapped}"));
    }
    Cow::Borrowed(path)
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

/// Returns `path` as a clean absolute path, taking a relative one from the current directory.
fn absolute_clean(path: &Path) -> PathBuf {
    if path.is_absolute() {
        clean_path(path)
    } else {
        clean_path(&std::env::current_dir().unwrap_or_default().join(path))
    }
}

/// Returns `target` relative to `base` using `/` separators.
pub(crate) fn relative_posix(target: &Path, base: &Path) -> String {
    let target_abs = absolute_clean(target);
    let base_abs = absolute_clean(base);
    let t_comps: Vec<Component<'_>> = target_abs.components().collect();
    let b_comps: Vec<Component<'_>> = base_abs.components().collect();
    let common = t_comps.iter().zip(b_comps.iter()).take_while(|(a, b)| a == b).count();
    if common == 0 && (target_abs.has_root() != base_abs.has_root()) {
        return target_abs.to_string_lossy().replace('\\', "/");
    }
    let ups = b_comps[common..].iter().filter(|comp| !matches!(comp, Component::RootDir | Component::CurDir));
    let mut parts: Vec<Cow<'_, str>> = ups.map(|_| Cow::Borrowed("..")).collect();
    for comp in &t_comps[common..] {
        let s = comp.as_os_str().to_string_lossy();
        if !s.is_empty() && s != "/" && s != "\\" {
            parts.push(s);
        }
    }
    if parts.is_empty() { ".".to_string() } else { parts.join("/") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_takes_any_pattern_that_fits() {
        assert!(matches("a/b.py", &["*.c".to_string(), "a/?.py".to_string()]));
        assert!(!matches("a/b.py", &["*.c".to_string()]));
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
