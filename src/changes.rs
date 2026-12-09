// SPDX-License-Identifier: MIT
//! Git diff helpers and token-level checks that verify changes edit only comments.

use std::fs;
use std::path::Path;

use crate::config::Resolver;
use crate::diff::{DiffAlgorithm, differences};
use crate::error::Result;
use crate::extract::{Language, code_lines, language_of, parse_code};
use crate::git::{HeadChange, HeadChanges, TrackedChange, head_changes, show_many};

/// Reports lines where `new` alters code rather than only comments relative to `old`.
fn code_differences(path: &str, old: &str, new: &str, algorithm: DiffAlgorithm) -> Vec<(usize, &'static str)> {
    let edits = "the change edits code, not only comments";
    let language = language_of(path);
    if language == Some(Language::Python) {
        let old_tree = parse_code(old, Language::Python);
        if let Ok(old_tokens) = old_tree.python_tokens(old) {
            let new_tree = parse_code(new, Language::Python);
            return match new_tree.python_tokens(new) {
                Ok(new_tokens) => {
                    differences(&old_tokens, &new_tokens, algorithm).into_iter().map(|line| (line, edits)).collect()
                }
                Err(err_line) => vec![(err_line.max(1), "Python cannot parse the file after the change")],
            };
        }
    } else if let Some(lang) = language {
        let (old_tree, new_tree) = (parse_code(old, lang), parse_code(new, lang));
        let old_tokens = old_tree.treesitter_tokens(old);
        let new_tokens = new_tree.treesitter_tokens(new);
        return differences(&old_tokens, &new_tokens, algorithm).into_iter().map(|line| (line, edits)).collect();
    }
    let (Some(old_lines), Some(new_lines)) = (code_lines(path, old), code_lines(path, new)) else {
        return vec![(1, "Tersely does not read the comments of this kind of file")];
    };
    differences(&old_lines, &new_lines, algorithm).into_iter().map(|line| (line, edits)).collect()
}

/// Checks working-tree edits against `HEAD` and reports non-comment changes.
pub(crate) fn code_changes(root: &Path, paths: &[String], resolver: &mut Resolver) -> Result<Vec<HeadChange>> {
    const UNREADABLE: &str = "the file is not text that Tersely reads";
    let HeadChanges { tracked, untracked } = head_changes(root, paths)?;
    let mut out: Vec<HeadChange> = Vec::new();
    let mut modified: Vec<String> = Vec::new();
    for TrackedChange { path, status } in tracked {
        if let Some(message) = status.whole_file_message() {
            out.push(HeadChange::new(path, 1, message));
        } else {
            modified.push(path);
        }
    }
    let names: Vec<&str> = modified.iter().map(String::as_str).collect();
    for (path, old) in modified.iter().zip(show_many(root, "HEAD", &names)?) {
        let Some(old) = old else {
            out.push(HeadChange::new(path.as_str(), 1, UNREADABLE));
            continue;
        };
        let Ok(new) = fs::read_to_string(root.join(path)) else {
            out.push(HeadChange::new(path.as_str(), 1, UNREADABLE));
            continue;
        };
        let algorithm = resolver.for_path(path)?.diff_algorithm;
        for (line, message) in code_differences(path, &old, &new, algorithm) {
            out.push(HeadChange::new(path.as_str(), line, message));
        }
    }
    out.extend(untracked.into_iter().map(HeadChange::untracked));
    out.sort();
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn diffs(path: &str, old: &str, new: &str) -> Vec<(usize, &'static str)> {
        code_differences(path, old, new, DiffAlgorithm::default())
    }
    use crate::git::{git, has_head};

    #[test]
    fn code_differences_handles_python_c_and_fallback_files() {
        assert_eq!(diffs("a.c", "/* Old. */ int x = 1;\n", "/* New. */ int x = 1;\n"), Vec::new());
        assert_eq!(
            diffs("a.c", "/* Old. */ int x = 1;\n", "/* Old. */ int x = 2;\n"),
            vec![(1, "the change edits code, not only comments")]
        );
        assert_eq!(diffs("a.py", "def f(): \"\"\"Doc.\"\"\"\n", "def f(): \"\"\"Other.\"\"\"\n"), Vec::new());
        assert_eq!(
            diffs("a.py", "def f(): \"\"\"Doc.\"\"\"\n", "def g(): \"\"\"Doc.\"\"\"\n"),
            vec![(1, "the change edits code, not only comments")]
        );
        assert_eq!(diffs("a.py", "def f():\n    \"A\" \"B\"\n    return 1\n", "def f():\n    return 1\n"), Vec::new());
        assert_ne!(diffs("a.py", "if x:\n    y = 1\nz = 2\n", "if x:\n    y = 1\n    z = 2\n"), Vec::new());
        let broken = diffs("a.py", "def f():\n    \"\"\"Doc.\"\"\"\n", "def f():\n");
        assert_eq!(broken[0].1, "Python cannot parse the file after the change");
        assert_eq!(diffs("a.toml", "# Old.\nkey = 1\n", "# New.\nkey = 1\n"), Vec::new());
        assert_eq!(
            diffs("a.toml", "# Old.\nkey = 1\n", "# Old.\nkey = 2\n"),
            vec![(2, "the change edits code, not only comments")]
        );
        assert_eq!(
            diffs("notes.txt", "a\n", "b\n"),
            vec![(1, "Tersely does not read the comments of this kind of file")]
        );
    }

    #[test]
    fn code_differences_diffs_the_code_by_the_algorithm_that_it_gets() {
        let lines = |spec: &str| spec.chars().map(|ch| format!("k = {ch}\n")).collect::<Vec<_>>().concat();
        let (old, new) = (lines("0210311"), lines("320221"));
        let by = |algorithm| -> Vec<usize> {
            code_differences("a.toml", &old, &new, algorithm).into_iter().map(|(line, _)| line).collect()
        };
        assert_eq!(by(DiffAlgorithm::Myers), [1, 3, 4]);
        assert_eq!(by(DiffAlgorithm::Patience), [1, 2]);
        assert_eq!(by(DiffAlgorithm::Histogram), [1, 5]);
    }

    #[test]
    fn code_changes_reports_code_edits_and_new_files_in_git_repo() -> std::result::Result<(), Box<dyn std::error::Error>>
    {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        assert!(!has_head(root));
        git(root, &["init", "-q"])?;
        git(root, &["config", "user.name", "t"])?;
        git(root, &["config", "user.email", "t@t"])?;
        fs::write(root.join("a.py"), "# Old.\nx = 1\n")?;
        fs::write(root.join("b.c"), "/* Old. */\nint x = 1;\n")?;
        git(root, &["add", "a.py", "b.c"])?;
        git(root, &["commit", "-qm", "base"])?;
        assert!(has_head(root));

        fs::write(root.join("a.py"), "# New.\nx = 1\n")?;
        fs::write(root.join("b.c"), "/* New. */\nint x = 2;\n")?;
        fs::write(root.join("c.py"), "y = 1\n")?;
        let found = code_changes(root, &[], &mut Resolver::new(root.to_path_buf(), None))?;
        assert_eq!(
            found,
            vec![HeadChange::new("b.c", 2, "the change edits code, not only comments"), HeadChange::untracked("c.py"),]
        );
        Ok(())
    }
}
