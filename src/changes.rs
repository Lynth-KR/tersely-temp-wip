// SPDX-License-Identifier: MIT
//! Git diff helpers and token-level checks that verify changes edit only comments.

use std::collections::HashSet;
use std::fs;
use std::path::Path;

use tree_sitter::{Node, Parser};

use crate::comments::extract::{
    comments_of, first_non_extra_named_child, is_comment_node, is_plain_python_string, python_language,
    sole_non_extra_named_child, ts_language_for, ts_language_of,
};
use crate::difflib::differences;
use crate::document::splitlines;
use crate::error::Result;
use crate::git::git;

/// Decodes C-style quoting produced by git around paths with quotes, backslashes, or control bytes.
#[cfg(test)]
fn unquote_c(quoted: &str) -> String {
    let chars: Vec<char> = quoted.chars().collect();
    if chars.len() < 2 {
        return String::new();
    }
    let mut out = Vec::new();
    let mut at = 1usize;
    let end = chars.len() - 1;
    while at < end {
        let ch = chars[at];
        if ch != '\\' {
            let mut buf = [0u8; 4];
            out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
            at += 1;
        } else if at + 1 < end && ('0'..='7').contains(&chars[at + 1]) {
            let mut value = 0u32;
            let mut count = 0usize;
            while count < 3
                && at + 1 + count < end
                && let Some(digit) = chars[at + 1 + count].to_digit(8)
            {
                value = value * 8 + digit;
                count += 1;
            }
            if let Ok(byte) = u8::try_from(value & 0xFF) {
                out.push(byte);
            }
            at += 1 + count;
        } else if at + 1 < end {
            let byte = match chars[at + 1] {
                'a' => 7,
                'b' => 8,
                'f' => 12,
                'n' => 10,
                'r' => 13,
                't' => 9,
                'v' => 11,
                '\\' => 92,
                '"' => 34,
                other => u8::try_from(u32::from(other) & 0xFF).unwrap_or_default(),
            };
            out.push(byte);
            at += 2;
        } else {
            break;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Extracts the new path from a `+++` diff header, returning `None` when no `b/` prefix exists.
#[cfg(test)]
fn diff_path(header: &str) -> Option<String> {
    let decoded = if header.starts_with('"') {
        unquote_c(header)
    } else {
        header.strip_suffix('\t').unwrap_or(header).to_string()
    };
    decoded.strip_prefix("b/").map(str::to_string)
}

/// Returns non-empty code lines of `text` with comments stripped as 1-based `(line, text)` pairs.
pub(crate) fn code_lines(path: &str, text: &str) -> Option<Vec<(usize, String)>> {
    let found = comments_of(path, text)?;
    let mut lines = Vec::new();
    for (index, line) in splitlines(text).into_iter().enumerate() {
        let number = index + 1;
        let prefix = if let Some(comment) = found.get(&number) {
            if !comment.after_code {
                continue;
            }
            let byte = line.char_indices().nth(comment.column).map_or(line.len(), |(idx, _)| idx);
            &line[..byte]
        } else {
            line
        };
        let code = prefix.trim_end();
        if !code.is_empty() {
            lines.push((number, code.to_string()));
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
    let mut docstrings = HashSet::new();
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        let first_stmt = match node.kind() {
            "module" => first_non_extra_named_child(node),
            "class_definition" | "function_definition" => {
                node.child_by_field_name("body").and_then(first_non_extra_named_child)
            }
            _ => None,
        };
        if let Some(first) = first_stmt
            && first.kind() == "expression_statement"
            && let Some(str_node) = sole_non_extra_named_child(first)
            && is_plain_python_string(str_node, src)
        {
            docstrings.insert(first.id());
        }
        let mut cursor = node.walk();
        let children: Vec<Node<'_>> = node.named_children(&mut cursor).filter(|child| !child.is_extra()).collect();
        for child in children.into_iter().rev() {
            stack.push(child);
        }
    }
    docstrings
}

fn resolve_pending_exits(out: &mut [LineToken], pending_exits: &mut Vec<usize>, line: usize) {
    for idx in pending_exits.drain(..) {
        out[idx].0 = line;
    }
}

fn emit_python_tokens(
    node: Node<'_>,
    src: &[u8],
    docstrings: &HashSet<usize>,
    pending_exits: &mut Vec<usize>,
    out: &mut Vec<LineToken>,
) {
    if is_comment_node(node) || docstrings.contains(&node.id()) {
        return;
    }
    if node.kind() == "block" {
        let enter_line = node.start_position().row + 1;
        resolve_pending_exits(out, pending_exits, enter_line);
        out.push((enter_line, ("<BLOCK_ENTER>".to_string(), Vec::new())));
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            emit_python_tokens(child, src, docstrings, pending_exits, out);
        }
        pending_exits.push(out.len());
        out.push((node.end_position().row + 1, ("<BLOCK_EXIT>".to_string(), Vec::new())));
        return;
    }
    if node.kind() != "module" && node.child_count() == 0 {
        let line = node.start_position().row + 1;
        resolve_pending_exits(out, pending_exits, line);
        out.push((line, (node.kind().to_string(), src[node.start_byte()..node.end_byte()].to_vec())));
        return;
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        emit_python_tokens(child, src, docstrings, pending_exits, out);
    }
}

/// One non-comment Python token paired with its raw source bytes and line number.
pub(crate) type LineToken = (usize, (String, Vec<u8>));

/// Tokenizes Python `text` via `tree-sitter-python`, omitting comments and docstrings.
pub(crate) fn python_tokens(text: &str) -> std::result::Result<Vec<LineToken>, usize> {
    let mut parser = Parser::new();
    if parser.set_language(python_language()).is_err() {
        return Err(1);
    }
    let src = text.as_bytes();
    let Some(tree) = parser.parse(src, None) else {
        return Err(1);
    };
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

/// Returns leaf tokens of `text` parsed with grammar `lang`, omitting comment nodes.
pub(crate) fn treesitter_tokens(text: &str, lang: &str) -> Vec<(usize, (String, Vec<u8>))> {
    let Some(language) = ts_language_for(lang) else {
        return Vec::new();
    };
    let mut parser = Parser::new();
    if parser.set_language(&language).is_err() {
        return Vec::new();
    }
    let src = text.as_bytes();
    let Some(tree) = parser.parse(src, None) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut stack = vec![tree.root_node()];
    while let Some(node) = stack.pop() {
        if is_comment_node(node) {
            continue;
        }
        if node.child_count() == 0 {
            out.push((
                node.start_position().row + 1,
                (node.kind().to_string(), src[node.start_byte()..node.end_byte()].to_vec()),
            ));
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
pub(crate) fn code_differences(path: &str, old: &str, new: &str) -> Vec<(usize, String)> {
    let edits = "the change edits code, not only comments";
    if path.strip_suffix(".py").is_some() {
        if let Ok(old_tokens) = python_tokens(old) {
            return match python_tokens(new) {
                Ok(new_tokens) => {
                    differences(&old_tokens, &new_tokens).into_iter().map(|line| (line, edits.to_string())).collect()
                }
                Err(err_line) => vec![(err_line.max(1), "Python cannot parse the file after the change".to_string())],
            };
        }
    } else if let Some(lang) = ts_language_of(path) {
        let old_tokens = treesitter_tokens(old, lang);
        let new_tokens = treesitter_tokens(new, lang);
        return differences(&old_tokens, &new_tokens).into_iter().map(|line| (line, edits.to_string())).collect();
    }
    let (Some(old_lines), Some(new_lines)) = (code_lines(path, old), code_lines(path, new)) else {
        return vec![(1, "Tersely does not read the comments of this kind of file".to_string())];
    };
    differences(&old_lines, &new_lines).into_iter().map(|line| (line, edits.to_string())).collect()
}

/// Checks working-tree edits against `HEAD` and reports non-comment changes.
pub(crate) fn code_changes(root: &Path, paths: &[String]) -> Result<Vec<(String, usize, String)>> {
    let mut diff_args = vec!["diff", "HEAD", "--no-renames", "--name-status", "-z", "--"];
    diff_args.extend(paths.iter().map(String::as_str));
    let diff_out = git(root, &diff_args)?;
    let fields: Vec<&str> = diff_out.split('\0').collect();

    let mut out: Vec<(String, usize, String)> = Vec::new();
    for &[status, path] in fields.as_chunks::<2>().0 {
        if status == "A" || status == "D" {
            let msg = if status == "A" { "the change adds the file" } else { "the change deletes the file" };
            out.push((path.to_string(), 1, msg.to_string()));
            continue;
        }
        let Ok(old) = git(root, &["show", &format!("HEAD:{path}")]) else {
            out.push((path.to_string(), 1, "the file is not text that Tersely reads".to_string()));
            continue;
        };
        let Ok(new) = fs::read_to_string(root.join(path)) else {
            out.push((path.to_string(), 1, "the file is not text that Tersely reads".to_string()));
            continue;
        };
        for (line, message) in code_differences(path, &old, &new) {
            out.push((path.to_string(), line, message));
        }
    }

    let mut ls_args = vec!["ls-files", "--others", "--exclude-standard", "-z", "--"];
    ls_args.extend(paths.iter().map(String::as_str));
    let untracked = git(root, &ls_args)?;
    for path in untracked.split('\0') {
        if !path.is_empty() {
            out.push((path.to_string(), 1, "the change adds the file".to_string()));
        }
    }
    out.sort();
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::has_head;

    #[test]
    fn diff_path_unquotes_c_escapes_and_strips_tab() {
        assert_eq!(diff_path("b/a b.py\t"), Some("a b.py".to_string()));
        assert_eq!(diff_path("\"b/a\\\"b.py\""), Some("a\"b.py".to_string()));
        assert_eq!(diff_path("\"b/\\303\\251.py\""), Some("\u{00e9}.py".to_string()));
        assert_eq!(diff_path("/dev/null"), None);
    }

    #[test]
    fn code_differences_handles_python_c_and_fallback_files() {
        assert_eq!(code_differences("a.c", "/* Old. */ int x = 1;\n", "/* New. */ int x = 1;\n"), Vec::new());
        assert_eq!(
            code_differences("a.c", "/* Old. */ int x = 1;\n", "/* Old. */ int x = 2;\n"),
            vec![(1, "the change edits code, not only comments".to_string())]
        );
        assert_eq!(
            code_differences("a.py", "def f(): \"\"\"Doc.\"\"\"\n", "def f(): \"\"\"Other.\"\"\"\n"),
            Vec::new()
        );
        assert_eq!(
            code_differences("a.py", "def f(): \"\"\"Doc.\"\"\"\n", "def g(): \"\"\"Doc.\"\"\"\n"),
            vec![(1, "the change edits code, not only comments".to_string())]
        );
        assert_eq!(
            code_differences("a.py", "def f():\n    \"A\" \"B\"\n    return 1\n", "def f():\n    return 1\n"),
            Vec::new()
        );
        assert_ne!(code_differences("a.py", "if x:\n    y = 1\nz = 2\n", "if x:\n    y = 1\n    z = 2\n"), Vec::new());
        let broken = code_differences("a.py", "def f():\n    \"\"\"Doc.\"\"\"\n", "def f():\n");
        assert_eq!(broken[0].1, "Python cannot parse the file after the change");
        assert_eq!(code_differences("a.toml", "# Old.\nkey = 1\n", "# New.\nkey = 1\n"), Vec::new());
        assert_eq!(
            code_differences("a.toml", "# Old.\nkey = 1\n", "# Old.\nkey = 2\n"),
            vec![(2, "the change edits code, not only comments".to_string())]
        );
        assert_eq!(
            code_differences("notes.txt", "a\n", "b\n"),
            vec![(1, "Tersely does not read the comments of this kind of file".to_string())]
        );
    }

    #[test]
    fn code_lines_handles_unicode_columns() -> std::result::Result<(), Box<dyn std::error::Error>> {
        let lines = code_lines("a.toml", "k = \"café\" # Label.\n# Full comment.\n").ok_or("missing TOML comments")?;
        assert_eq!(lines, vec![(1, "k = \"café\"".to_string())]);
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
        let found = code_changes(root, &[])?;
        assert_eq!(
            found,
            vec![
                ("b.c".to_string(), 2, "the change edits code, not only comments".to_string()),
                ("c.py".to_string(), 1, "the change adds the file".to_string()),
            ]
        );
        Ok(())
    }
}
