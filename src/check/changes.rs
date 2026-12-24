// SPDX-License-Identifier: MIT
//! This module checks that a change edits only comments.
//! It compares the tokens of the code before and after the change.
//! For a file without a Tree-sitter grammar, it compares the lines of code instead.
//! It does the same for Python text that does not parse at `HEAD`.

use std::fs;
use std::path::Path;

use crate::infra::diff::{DiffAlgorithm, changed_line_numbers};
use crate::infra::git::{TrackedChange, WorkingTreeChanges, texts_or_none_at, working_tree_changes};
use crate::outcome::diagnostic::ChangeFinding;
use crate::outcome::error::Result;
use crate::parse::{FileKind, Language, code_lines, parse_code};
use crate::project::{Head, Project};
use crate::text::position::LineNumber;

const CODE_EDIT_MESSAGE: &str = "the change edits code, not only comments";

/// Reports lines where `new` alters code rather than only comments relative to `old`, in `path` of kind `kind`.
fn code_differences(
    path: &str,
    kind: Option<FileKind>,
    old: &str,
    new: &str,
    algorithm: DiffAlgorithm,
) -> Vec<(LineNumber, &'static str)> {
    let language = kind.and_then(FileKind::language);
    // Tree-sitter reads a docstring as a string statement.
    // `python_tokens` drops the docstrings with the comments.
    if language == Some(Language::Python) {
        let old_tree = parse_code(old, Language::Python);
        // A file that Python cannot parse at `HEAD` is no fault of the change, so the check compares its lines instead.
        if let Ok(old_tokens) = old_tree.python_tokens(old) {
            let new_tree = parse_code(new, Language::Python);
            return match new_tree.python_tokens(new) {
                Ok(new_tokens) => changed_line_numbers(&old_tokens, &new_tokens, algorithm)
                    .into_iter()
                    .map(|number| (number, CODE_EDIT_MESSAGE))
                    .collect(),
                Err(error_number) => {
                    vec![(error_number, "Python cannot parse the file after the change")]
                }
            };
        }
    } else if let Some(language) = language {
        let (old_tree, new_tree) = (parse_code(old, language), parse_code(new, language));
        let old_tokens = old_tree.treesitter_tokens(old);
        let new_tokens = new_tree.treesitter_tokens(new);
        return changed_line_numbers(&old_tokens, &new_tokens, algorithm)
            .into_iter()
            .map(|number| (number, CODE_EDIT_MESSAGE))
            .collect();
    }
    let read_code_lines = |text| kind.and_then(|file_kind| code_lines(path, file_kind, text));
    let (Some(old_lines), Some(new_lines)) = (read_code_lines(old), read_code_lines(new)) else {
        return vec![(LineNumber::FIRST, "Tersely does not read the comments of this kind of file")];
    };
    changed_line_numbers(&old_lines, &new_lines, algorithm)
        .into_iter()
        .map(|number| (number, CODE_EDIT_MESSAGE))
        .collect()
}

/// Checks working-tree edits against `HEAD` and reports non-comment changes.
pub(crate) fn code_changes(root: &Path, paths: &[String], project: &mut Project) -> Result<Vec<ChangeFinding>> {
    const UNREADABLE: &str = "the file is not text that Tersely reads";
    let WorkingTreeChanges { tracked, untracked } = working_tree_changes(root, paths)?;
    let mut findings: Vec<ChangeFinding> = Vec::new();
    let mut modified_paths: Vec<String> = Vec::new();
    for TrackedChange { path, status } in tracked {
        if let Some(message) = status.whole_file_message() {
            findings.push(ChangeFinding::new(path, LineNumber::FIRST, message));
        } else {
            modified_paths.push(path);
        }
    }
    let modified_names: Vec<&str> = modified_paths.iter().map(String::as_str).collect();
    for (path, old_text) in modified_paths.iter().zip(texts_or_none_at(root, "HEAD", &modified_names)?) {
        let Some(old_text) = old_text else {
            findings.push(ChangeFinding::new(path.as_str(), LineNumber::FIRST, UNREADABLE));
            continue;
        };
        let Ok(new_text) = fs::read_to_string(root.join(path)) else {
            findings.push(ChangeFinding::new(path.as_str(), LineNumber::FIRST, UNREADABLE));
            continue;
        };
        let file = project.file(path, Head::Text(&new_text))?;
        for (number, message) in code_differences(path, file.kind, &old_text, &new_text, file.config.diff_algorithm) {
            findings.push(ChangeFinding::new(path.as_str(), number, message));
        }
    }
    findings.extend(untracked.into_iter().map(ChangeFinding::untracked));
    findings.sort();
    Ok(findings)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infra::git::{git, has_head};

    fn code_diffs(path: &str, old: &str, new: &str) -> Vec<(usize, &'static str)> {
        let differences = code_differences(path, FileKind::from_name(path), old, new, DiffAlgorithm::default());
        differences.into_iter().map(|(number, message)| (number.get(), message)).collect()
    }

    #[test]
    fn code_differences_handles_python_c_and_fallback_files() {
        assert_eq!(code_diffs("a.c", "/* Old. */ int x = 1;\n", "/* New. */ int x = 1;\n"), Vec::new());
        assert_eq!(
            code_diffs("a.c", "/* Old. */ int x = 1;\n", "/* Old. */ int x = 2;\n"),
            vec![(1, CODE_EDIT_MESSAGE)]
        );
        assert_eq!(code_diffs("a.py", "def f(): \"\"\"Doc.\"\"\"\n", "def f(): \"\"\"Other.\"\"\"\n"), Vec::new());
        assert_eq!(
            code_diffs("a.py", "def f(): \"\"\"Doc.\"\"\"\n", "def g(): \"\"\"Doc.\"\"\"\n"),
            vec![(1, CODE_EDIT_MESSAGE)]
        );
        assert_eq!(
            code_diffs("a.py", "def f():\n    \"A\" \"B\"\n    return 1\n", "def f():\n    return 1\n"),
            Vec::new()
        );
        assert_ne!(code_diffs("a.py", "if x:\n    y = 1\nz = 2\n", "if x:\n    y = 1\n    z = 2\n"), Vec::new());
        let broken_diff = code_diffs("a.py", "def f():\n    \"\"\"Doc.\"\"\"\n", "def f():\n");
        assert_eq!(broken_diff[0].1, "Python cannot parse the file after the change");
        assert_eq!(code_diffs("a.toml", "# Old.\nkey = 1\n", "# New.\nkey = 1\n"), Vec::new());
        assert_eq!(code_diffs("a.toml", "# Old.\nkey = 1\n", "# Old.\nkey = 2\n"), vec![(2, CODE_EDIT_MESSAGE)]);
        assert_eq!(
            code_diffs("notes.txt", "a\n", "b\n"),
            vec![(1, "Tersely does not read the comments of this kind of file")]
        );
    }

    #[test]
    fn a_script_without_an_extension_has_the_language_of_its_shebang() {
        let old = "#!/usr/bin/env python3\ndef f():\n    \"\"\"Old.\"\"\"\n";
        let new = "#!/usr/bin/env python3\ndef f():\n    \"\"\"New.\"\"\"\n";
        let kind = crate::project::File::of("bin/tool", new, &crate::settings::config::Config::default()).kind;
        assert_eq!(code_differences("bin/tool", kind, old, new, DiffAlgorithm::default()), Vec::new());
    }

    #[test]
    fn code_differences_uses_the_configured_diff_algorithm() {
        let build_lines = |spec: &str| spec.chars().map(|ch| format!("k = {ch}\n")).collect::<Vec<_>>().concat();
        let (old, new) = (build_lines("0210311"), build_lines("320221"));
        let changed_with = |algorithm| -> Vec<usize> {
            let kind = FileKind::from_name("a.toml");
            code_differences("a.toml", kind, &old, &new, algorithm)
                .into_iter()
                .map(|(number, _)| number.get())
                .collect()
        };
        assert_eq!(changed_with(DiffAlgorithm::Myers), [1, 3, 4, 5]);
        assert_eq!(changed_with(DiffAlgorithm::Patience), [1, 2]);
        assert_eq!(changed_with(DiffAlgorithm::Histogram), [1, 5]);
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
        let findings = code_changes(root, &[], &mut Project::new(root.to_path_buf(), None))?;
        assert_eq!(
            findings,
            vec![ChangeFinding::new("b.c", LineNumber::new(2), CODE_EDIT_MESSAGE), ChangeFinding::untracked("c.py"),]
        );
        Ok(())
    }
}
