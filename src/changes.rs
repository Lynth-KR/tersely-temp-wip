// SPDX-License-Identifier: MIT
//! Git diff helpers and token-level checks that verify changes edit only comments.

use std::collections::HashSet;
use std::fs;
use std::path::Path;

use tree_sitter::{Node, Parser, Tree};

use crate::config::Resolver;
use crate::diff::{DiffAlgorithm, differences};
use crate::error::Result;
use crate::extract::comments::extract::{
    Language, comments_of, first_non_extra_named_child, is_comment_node, language_of, python_docstring_statements,
    ts_language_for,
};
use crate::git::{HeadChange, HeadChanges, TrackedChange, head_changes, show_many};

/// Returns non-empty code lines of `text` with comments stripped as 1-based `(line, text)` pairs.
fn code_lines<'a>(path: &str, text: &'a str) -> Option<Vec<(usize, &'a str)>> {
    let found = comments_of(path, text)?;
    let mut lines = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let number = index + 1;
        let prefix = if let Some(comment) = found.get(&number) {
            let Some(column) = comment.after_code else {
                continue;
            };
            &line[..column.min(line.len())]
        } else {
            line
        };
        let code = prefix.trim_end();
        if !code.is_empty() {
            lines.push((number, code));
        }
    }
    Some(lines)
}

fn first_syntax_error_line(root: Node<'_>) -> usize {
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        if node.is_error() || node.is_missing() {
            return node.start_position().row + 1;
        }
        if node.has_error() {
            let count = node.child_count();
            for i in (0..count).rev() {
                if let Some(child) = node.child(i)
                    && child.has_error()
                {
                    stack.push(child);
                }
            }
        }
    }
    1
}

fn first_empty_block_line(root: Node<'_>) -> Option<usize> {
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        if node.kind() == "block" && first_non_extra_named_child(node).is_none() {
            return Some(node.start_position().row + 1);
        }
        let mut cursor = node.walk();
        let children: Vec<Node<'_>> = node.named_children(&mut cursor).filter(|child| !child.is_extra()).collect();
        for child in children.into_iter().rev() {
            stack.push(child);
        }
    }
    None
}

fn collect_python_docstring_stmts(root: Node<'_>, src: &[u8]) -> HashSet<usize> {
    python_docstring_statements(root, src).into_iter().map(|(statement, _)| statement.id()).collect()
}

fn resolve_pending_exits(out: &mut [Token<'_>], pending_exits: &mut Vec<usize>, line: usize) {
    for idx in pending_exits.drain(..) {
        out[idx].0 = line;
    }
}

fn emit_python_tokens<'a>(
    node: Node<'a>,
    src: &'a [u8],
    docstrings: &HashSet<usize>,
    pending_exits: &mut Vec<usize>,
    out: &mut Vec<Token<'a>>,
) {
    if is_comment_node(node) || docstrings.contains(&node.id()) {
        return;
    }
    if node.kind() == "block" {
        let enter_line = node.start_position().row + 1;
        resolve_pending_exits(out, pending_exits, enter_line);
        out.push((enter_line, ("<BLOCK_ENTER>", &[])));
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            emit_python_tokens(child, src, docstrings, pending_exits, out);
        }
        pending_exits.push(out.len());
        out.push((node.end_position().row + 1, ("<BLOCK_EXIT>", &[])));
        return;
    }
    if node.kind() != "module" && node.child_count() == 0 {
        let line = node.start_position().row + 1;
        resolve_pending_exits(out, pending_exits, line);
        out.push(leaf_token(node, src));
        return;
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        emit_python_tokens(child, src, docstrings, pending_exits, out);
    }
}

/// One non-comment leaf of a syntax tree: its line number, its node kind and its source bytes.
type Token<'a> = (usize, (&'a str, &'a [u8]));

fn leaf_token<'a>(node: Node<'a>, src: &'a [u8]) -> Token<'a> {
    (node.start_position().row + 1, (node.kind(), &src[node.start_byte()..node.end_byte()]))
}

/// Parses `text` with the grammar of `lang`.
fn parse(text: &str, lang: Language) -> Option<Tree> {
    let mut parser = Parser::new();
    parser.set_language(ts_language_for(lang)).ok()?;
    parser.parse(text, None)
}

/// Tokenizes Python `text` from its `tree`, omitting comments and docstrings.
///
/// A missing tree, a syntax error and an empty block give the line of the first problem.
fn python_tokens<'a>(tree: Option<&'a Tree>, text: &'a str) -> std::result::Result<Vec<Token<'a>>, usize> {
    let Some(tree) = tree else {
        return Err(1);
    };
    let src = text.as_bytes();
    let root = tree.root_node();
    if root.has_error() {
        return Err(first_syntax_error_line(root));
    }
    if let Some(line) = first_empty_block_line(root) {
        return Err(line);
    }
    let docstrings = collect_python_docstring_stmts(root, src);
    let mut out = Vec::new();
    let mut pending_exits = Vec::new();
    emit_python_tokens(root, src, &docstrings, &mut pending_exits, &mut out);
    let eof_line = text.lines().count() + 1;
    resolve_pending_exits(&mut out, &mut pending_exits, eof_line);
    Ok(out)
}

/// Returns the leaf tokens of `tree`, omitting comment nodes.
fn treesitter_tokens<'a>(tree: Option<&'a Tree>, text: &'a str) -> Vec<Token<'a>> {
    let Some(tree) = tree else {
        return Vec::new();
    };
    let src = text.as_bytes();
    let mut out = Vec::new();
    let mut stack = vec![tree.root_node()];
    while let Some(node) = stack.pop() {
        if is_comment_node(node) {
            continue;
        }
        if node.child_count() == 0 {
            out.push(leaf_token(node, src));
        } else {
            let count = node.child_count();
            for i in (0..count).rev() {
                if let Some(child) = node.child(i) {
                    stack.push(child);
                }
            }
        }
    }
    out
}

/// Reports lines where `new` alters code rather than only comments relative to `old`.
fn code_differences(path: &str, old: &str, new: &str, algorithm: DiffAlgorithm) -> Vec<(usize, &'static str)> {
    let edits = "the change edits code, not only comments";
    let language = language_of(path);
    if language == Some(Language::Python) {
        let old_tree = parse(old, Language::Python);
        if let Ok(old_tokens) = python_tokens(old_tree.as_ref(), old) {
            let new_tree = parse(new, Language::Python);
            return match python_tokens(new_tree.as_ref(), new) {
                Ok(new_tokens) => {
                    differences(&old_tokens, &new_tokens, algorithm).into_iter().map(|line| (line, edits)).collect()
                }
                Err(err_line) => vec![(err_line.max(1), "Python cannot parse the file after the change")],
            };
        }
    } else if let Some(lang) = language {
        let (old_tree, new_tree) = (parse(old, lang), parse(new, lang));
        let old_tokens = treesitter_tokens(old_tree.as_ref(), old);
        let new_tokens = treesitter_tokens(new_tree.as_ref(), new);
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
    fn code_lines_handles_unicode_columns() -> std::result::Result<(), Box<dyn std::error::Error>> {
        let lines = code_lines("a.toml", "k = \"café\" # Label.\n# Full comment.\n").ok_or("missing TOML comments")?;
        assert_eq!(lines, vec![(1, "k = \"café\"")]);
        Ok(())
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
