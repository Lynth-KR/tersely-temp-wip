// SPDX-License-Identifier: MIT
//! Gives the tokens of the code of a file without its comments and docstrings.

use std::collections::HashSet;

use tree_sitter::{Node, Parser, Tree};

use super::comments::extract::{
    Language, comments_of, first_non_extra_named_child, is_comment_node, python_docstring_statements, ts_language_for,
};

/// Returns non-empty code lines of `text` with comments stripped as 1-based `(line, text)` pairs.
#[must_use]
pub fn code_lines<'a>(path: &str, text: &'a str) -> Option<Vec<(usize, &'a str)>> {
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
pub(crate) type Token<'a> = (usize, (&'a str, &'a [u8]));

fn leaf_token<'a>(node: Node<'a>, src: &'a [u8]) -> Token<'a> {
    (node.start_position().row + 1, (node.kind(), &src[node.start_byte()..node.end_byte()]))
}

/// The syntax tree of a text, or nothing when the grammar of its language cannot parse it.
/// The tokens that it gives borrow from the tree.
pub struct Syntax(Option<Tree>);

/// Parses `text` with the grammar of `lang`.
#[must_use]
pub fn parse_code(text: &str, lang: Language) -> Syntax {
    let mut parser = Parser::new();
    Syntax(parser.set_language(ts_language_for(lang)).ok().and_then(|()| parser.parse(text, None)))
}

impl Syntax {
    /// Tokenizes Python `text` from its tree, omitting comments and docstrings.
    ///
    /// A missing tree, a syntax error and an empty block give the line of the first problem.
    pub fn python_tokens<'a>(&'a self, text: &'a str) -> Result<Vec<Token<'a>>, usize> {
        let Some(tree) = self.0.as_ref() else {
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

    /// Returns the leaf tokens of the tree, omitting comment nodes.
    #[must_use]
    pub fn treesitter_tokens<'a>(&'a self, text: &'a str) -> Vec<Token<'a>> {
        let Some(tree) = self.0.as_ref() else {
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_lines_handles_unicode_columns() -> Result<(), Box<dyn std::error::Error>> {
        let lines = code_lines("a.toml", "k = \"café\" # Label.\n# Full comment.\n").ok_or("missing TOML comments")?;
        assert_eq!(lines, vec![(1, "k = \"café\"")]);
        Ok(())
    }
}
