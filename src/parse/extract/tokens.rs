// SPDX-License-Identifier: MIT
//! This module produces the tokens of the code of a file without its comments and docstrings.
//!
//! `src/check/changes.rs` compares the tokens of two versions of a file.
//! So it can detect a change of the comments alone.
//! The comments and the docstrings that this module omits are the ones that the parse layer reads.

use std::collections::{BTreeMap, HashSet};

use tree_sitter::{Node, Parser, Tree};

use crate::parse::kind::FileKind;
use crate::text::position::{ByteInLine, LineNumber};

use super::comments_with;
use super::doc::DocSyntaxByLanguage;
use super::python::docstrings as python_docstrings;
use super::treesitter::is_comment_node;
use crate::parse::language::{Language, compiled_grammar_of};

/// Returns non-empty code lines of `text`, the source of the file `path` of the kind `kind`, with comments stripped.
/// A line that a comment covers retains only the code before the comment.
/// Only the first line of a comment after code has such code.
pub(crate) fn code_lines<'a>(path: &str, kind: FileKind, text: &'a str) -> Option<Vec<(LineNumber, &'a str)>> {
    // A file kind without a Tree-sitter grammar has no doc format, so this function selects none.
    // Python text that does not parse at `HEAD` reaches this function too, and its docstrings count as code.
    let comments = comments_with(path, kind, text, &DocSyntaxByLanguage::default())?;
    let mut first_comment_by_line: BTreeMap<LineNumber, Option<ByteInLine>> = BTreeMap::new();
    for comment in &comments {
        for (line_index, line) in comment.lines.iter().enumerate() {
            let code_end = (line_index == 0 && comment.follows_code).then_some(line.start);
            let entry = first_comment_by_line.entry(line.number).or_insert(code_end);
            // `None` marks a comment from the start of the line, and it orders before each column.
            *entry = (*entry).min(code_end);
        }
    }
    let mut lines = Vec::new();
    for (line_index, line) in text.lines().enumerate() {
        let number = LineNumber::of_index(line_index);
        let prefix = match first_comment_by_line.get(&number) {
            Some(None) => continue,
            Some(Some(comment_start)) => &line[..comment_start.get().min(line.len())],
            None => line,
        };
        let code_prefix = prefix.trim_end();
        if !code_prefix.is_empty() {
            lines.push((number, code_prefix));
        }
    }
    Some(lines)
}

fn first_syntax_error_line(root: Node<'_>) -> LineNumber {
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        if node.is_error() || node.is_missing() {
            return LineNumber::of_index(node.start_position().row);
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
    LineNumber::FIRST
}

fn first_empty_block_line(root: Node<'_>) -> Option<LineNumber> {
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        let mut cursor = node.walk();
        if node.kind() == "block" && !node.named_children(&mut cursor).any(|child| !child.is_extra()) {
            return Some(LineNumber::of_index(node.start_position().row));
        }
        let mut cursor = node.walk();
        let children: Vec<Node<'_>> = node.named_children(&mut cursor).filter(|child| !child.is_extra()).collect();
        for child in children.into_iter().rev() {
            stack.push(child);
        }
    }
    None
}

fn resolve_pending_exits(tokens: &mut [Token<'_>], pending_exits: &mut Vec<usize>, line: LineNumber) {
    for token_index in pending_exits.drain(..) {
        tokens[token_index].0 = line;
    }
}

fn emit_python_tokens<'a>(
    node: Node<'a>,
    source_bytes: &'a [u8],
    docstrings: &HashSet<usize>,
    pending_exits: &mut Vec<usize>,
    tokens: &mut Vec<Token<'a>>,
) {
    if is_comment_node(node, Language::Python) || docstrings.contains(&node.id()) {
        return;
    }
    if node.kind() == "block" {
        let enter_line = LineNumber::of_index(node.start_position().row);
        resolve_pending_exits(tokens, pending_exits, enter_line);
        tokens.push((enter_line, ("<BLOCK_ENTER>", &[])));
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            emit_python_tokens(child, source_bytes, docstrings, pending_exits, tokens);
        }
        // A comment after the last statement of a block moves the end of the block in the tree.
        // So the exit receives the line of the next token, which no comment moves.
        pending_exits.push(tokens.len());
        tokens.push((LineNumber::of_index(node.end_position().row), ("<BLOCK_EXIT>", &[])));
        return;
    }
    // An empty file is a `module` with no child, and a file of comments only is a `module` with comment children.
    // So the `module` produces no token, and a comment added to an empty file changes no token.
    if node.kind() != "module" && node.child_count() == 0 {
        let line = LineNumber::of_index(node.start_position().row);
        resolve_pending_exits(tokens, pending_exits, line);
        tokens.push(leaf_token(node, source_bytes));
        return;
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        emit_python_tokens(child, source_bytes, docstrings, pending_exits, tokens);
    }
}

/// This type is one non-comment leaf of a syntax tree, or a marker of the start or the end of a Python block.
/// It contains the line number, the node kind and the source bytes of the leaf.
/// A marker has its name in place of the node kind, and it has no bytes.
pub(crate) type Token<'a> = (LineNumber, (&'a str, &'a [u8]));

fn leaf_token<'a>(node: Node<'a>, source_bytes: &'a [u8]) -> Token<'a> {
    (LineNumber::of_index(node.start_position().row), (node.kind(), &source_bytes[node.start_byte()..node.end_byte()]))
}

/// This struct contains the language of a text and the syntax tree of that text.
/// The tree is `None` when the parser rejects the grammar or returns no tree.
/// Text with a syntax error has a tree with error nodes.
/// The tokens that this struct returns borrow from the tree.
pub(crate) struct ParsedCode {
    tree: Option<Tree>,
    language: Language,
}

pub(crate) fn parse_code(text: &str, language: Language) -> ParsedCode {
    let mut parser = Parser::new();
    let tree =
        parser.set_language(&compiled_grammar_of(language).language).ok().and_then(|()| parser.parse(text, None));
    ParsedCode { tree, language }
}

impl ParsedCode {
    /// Tokenizes Python `text` from its tree, omitting comments and docstrings.
    ///
    /// The error is the line of the first problem: a missing tree, a syntax error or an empty block.
    pub(crate) fn python_tokens<'a>(&'a self, text: &'a str) -> Result<Vec<Token<'a>>, LineNumber> {
        let Some(tree) = self.tree.as_ref() else {
            return Err(LineNumber::FIRST);
        };
        let source_bytes = text.as_bytes();
        let root = tree.root_node();
        if root.has_error() {
            return Err(first_syntax_error_line(root));
        }
        // Python rejects a block that contains only comments, and the grammar accepts it without an error.
        if let Some(line) = first_empty_block_line(root) {
            return Err(line);
        }
        let docstrings: HashSet<usize> =
            python_docstrings(root, source_bytes).into_iter().map(|(node, _)| node.id()).collect();
        let mut tokens = Vec::new();
        let mut pending_exits = Vec::new();
        emit_python_tokens(root, source_bytes, &docstrings, &mut pending_exits, &mut tokens);
        let eof_line = LineNumber::of_index(text.lines().count());
        resolve_pending_exits(&mut tokens, &mut pending_exits, eof_line);
        Ok(tokens)
    }

    /// Returns the leaf tokens of the tree, omitting comment nodes.
    pub(crate) fn treesitter_tokens<'a>(&'a self, text: &'a str) -> Vec<Token<'a>> {
        let Some(tree) = self.tree.as_ref() else {
            return Vec::new();
        };
        let source_bytes = text.as_bytes();
        let mut tokens = Vec::new();
        let mut stack = vec![tree.root_node()];
        while let Some(node) = stack.pop() {
            if is_comment_node(node, self.language) {
                continue;
            }
            if node.child_count() == 0 {
                tokens.push(leaf_token(node, source_bytes));
            } else {
                let count = node.child_count();
                for i in (0..count).rev() {
                    if let Some(child) = node.child(i) {
                        stack.push(child);
                    }
                }
            }
        }
        tokens
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_lines_handles_unicode_columns() -> Result<(), Box<dyn std::error::Error>> {
        let kind = FileKind::from_name("a.toml").ok_or("no kind of TOML")?;
        let lines =
            code_lines("a.toml", kind, "k = \"café\" # Label.\n# Full comment.\n").ok_or("missing TOML comments")?;
        assert_eq!(lines, vec![(LineNumber::FIRST, "k = \"café\"")]);
        Ok(())
    }

    #[test]
    fn a_docstring_produces_no_token() {
        let text = "def f():\n    \"\"\"Doc.\"\"\"\n    return 1\n";
        let parsed = parse_code(text, Language::Python);
        let tokens = parsed.python_tokens(text).unwrap_or_default();
        assert!(!tokens.iter().any(|(_, (_, bytes))| bytes.starts_with(b"\"\"\"")), "{tokens:?}");
        assert!(tokens.iter().any(|(_, (_, bytes))| *bytes == b"return"));
    }
}
