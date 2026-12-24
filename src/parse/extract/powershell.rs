// SPDX-License-Identifier: MIT
//! This module marks the comments of a PowerShell file that are comment-based help, as `Get-Help` finds them.
//!
//! It shows the syntax tree of `tree-sitter-powershell` as what `HelpCommentsParser.cs` reads.
//! That is the tokens of the file in the order of the source.
//! It also provides the functions and the script with the places that the tests of the parser need.

pub(crate) mod help_comments_parser;
#[cfg(test)]
mod tests;

use tree_sitter::Node;

use super::treesitter::{comment_nodes, parse_tree, piece};
use super::{CommentForm, Piece};
use crate::parse::language::{Language, compiled_grammar_of};
use crate::text::position::{ByteInLine, ByteOffset};
use help_comments_parser::{Found, Function, Owner, Script, Token, TokenKind, get_help_comment_tokens};

/// This enum says which places of a file contain the help of a script and of a function.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Places {
    /// A `.ps1` file has the places of a function, and the beginning and the end of the file.
    Script,
    /// A `.psm1` file has the places of a function only, because `Get-Help` does not treat a module file as a script.
    Module,
    /// A `.psd1` file is a data file, which has no place of help.
    Data,
}

/// Reports whether the comment node `node` of `text` is the text of a string and is not a comment.
/// The grammar allows a comment between the parts of an expandable string, such as `$name` and the text after it.
/// It also reads the rest of a string as a comment after an error.
/// A comment starts with `#` or `<#`, so a node that starts otherwise is such text.
/// So is a node that has such a string as its parent.
/// A comment inside a subexpression of the string has the subexpression as its parent, and it stays.
pub(crate) fn false_comment(node: Node<'_>, text: &str) -> bool {
    let start = text.get(node.byte_range()).unwrap_or_default();
    CommentForm::of_piece(Language::PowerShell, start).is_none()
        || node.parent().is_some_and(|parent| {
            matches!(parent.kind(), "expandable_string_literal" | "expandable_here_string_literal")
        })
}

/// This struct is the tokens of a file, with the start byte of each.
pub(super) struct Tokens<'a> {
    pub(super) tokens: Vec<Token<'a>>,
    starts: Vec<usize>,
}

impl Tokens<'_> {
    /// Returns the index of the first token that starts at `byte` or after it, as `FirstTokenInExtent` does.
    fn first_at(&self, byte: usize) -> usize {
        self.starts.partition_point(|&start| start < byte)
    }
}

/// Returns the tokens of the tree `root` of `text`, the leaves of the tree.
/// The tokenizer produces a `NewLine` token for each line end, which no function reads, so the tokens contain none.
/// They end with a token at the end of the text, as the tokens of the tokenizer end with `EndOfInput`.
pub(super) fn tokens_of<'a>(root: Node<'_>, text: &'a str) -> Tokens<'a> {
    let mut tokens = Vec::new();
    let mut starts = Vec::new();
    let mut cursor = root.walk();
    'walk: loop {
        let node = cursor.node();
        // A leaf without bytes is not a token of the tokenizer.
        // An example is a node that the parser inserts for a missing token.
        if node.child_count() == 0 && node.start_byte() < node.end_byte() {
            let comment = node.kind() == "comment" && !false_comment(node, text);
            tokens.push(Token {
                kind: if comment { TokenKind::Comment } else { TokenKind::Other },
                start_line: node.start_position().row + 1,
                end_line: node.end_position().row + 1,
                column: ByteInLine::new(node.start_position().column),
                text: if comment { &text[node.byte_range()] } else { "" },
            });
            starts.push(node.start_byte());
        }
        if cursor.goto_first_child() {
            continue;
        }
        loop {
            if cursor.goto_next_sibling() {
                continue 'walk;
            }
            if !cursor.goto_parent() {
                break 'walk;
            }
        }
    }
    let end_line = text.matches('\n').count() + 1;
    tokens.push(Token { kind: TokenKind::Other, start_line: end_line, end_line, column: ByteInLine::ZERO, text: "" });
    starts.push(text.len());
    Tokens { tokens, starts }
}

/// Returns the first tokens of the parameters in the `parameter_list` among the children of `node`.
fn parameters_in(node: Node<'_>, tokens: &Tokens<'_>) -> Vec<usize> {
    let mut cursor = node.walk();
    let Some(list) = node.children(&mut cursor).find(|child| child.kind() == "parameter_list") else {
        return Vec::new();
    };
    let mut inner = list.walk();
    list.children(&mut inner)
        .filter(|child| child.kind() == "script_parameter")
        .map(|child| tokens.first_at(child.start_byte()))
        .collect()
}

/// Returns the parameters that a `function_statement` or a `program` declares.
/// A function declares them in `function f($a)` or in the `param` block of its body.
/// A script declares them in its `param` block.
fn parameters_of(node: Node<'_>, tokens: &Tokens<'_>) -> Vec<usize> {
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        match child.kind() {
            "function_parameter_declaration" | "param_block" => return parameters_in(child, tokens),
            "script_block" => {
                let mut inner = child.walk();
                if let Some(block) = child.children(&mut inner).find(|inner| inner.kind() == "param_block") {
                    return parameters_in(block, tokens);
                }
            }
            _ => {}
        }
    }
    Vec::new()
}

/// Returns the function of a `function_statement`, or `None` when its braces are missing.
fn function_of(node: Node<'_>, tokens: &Tokens<'_>) -> Option<Function> {
    let mut cursor = node.walk();
    let children: Vec<Node<'_>> = node.children(&mut cursor).collect();
    let open = children.iter().find(|child| child.kind() == "{")?;
    let close = children.iter().rev().find(|child| child.kind() == "}")?;
    Some(Function {
        keyword: tokens.first_at(node.start_byte()),
        open: tokens.first_at(open.start_byte()),
        close: tokens.first_at(close.start_byte()),
        parameters: parameters_of(node, tokens),
    })
}

/// Returns the script that the root `program` produces.
fn script_of(root: Node<'_>, tokens: &Tokens<'_>) -> Script {
    let mut cursor = root.walk();
    let list = root.children(&mut cursor).find(|child| child.kind() == "statement_list");
    let first_function_line = list.and_then(|list| {
        let mut inner = list.walk();
        let first = list.children(&mut inner).find(|child| !child.is_extra());
        first.filter(|node| node.kind() == "function_statement").map(|node| node.start_position().row + 1)
    });
    Script { first_function_line, parameters: parameters_of(root, tokens) }
}

/// Returns the nodes `function_statement` of the tree, in the order of the source.
fn function_nodes(root: Node<'_>) -> Vec<Node<'_>> {
    let mut found = Vec::new();
    let mut cursor = root.walk();
    'walk: loop {
        if cursor.node().kind() == "function_statement" {
            found.push(cursor.node());
        }
        if cursor.goto_first_child() {
            continue;
        }
        loop {
            if cursor.goto_next_sibling() {
                continue 'walk;
            }
            if !cursor.goto_parent() {
                break 'walk;
            }
        }
    }
    found
}

/// Returns, for each comment node of `nodes`, whether it is a help block or the comment of a parameter.
/// `nodes` are the comment nodes of the tree `root` of `text`.
pub(crate) fn help_marks(root: Node<'_>, text: &str, nodes: &[Node<'_>], places: Places) -> Vec<bool> {
    if places == Places::Data || root.kind() != "program" {
        return vec![false; nodes.len()];
    }
    let tokens = tokens_of(root, text);
    let mut found: Vec<Found> = function_nodes(root)
        .into_iter()
        .filter_map(|node| function_of(node, &tokens))
        .map(|function| get_help_comment_tokens(&tokens.tokens, Owner::Function(&function)))
        .collect();
    if places == Places::Script {
        found.push(get_help_comment_tokens(&tokens.tokens, Owner::Script(&script_of(root, &tokens))));
    }
    let marked: std::collections::BTreeSet<usize> = found
        .iter()
        .flat_map(|found| found.blocks.iter().chain(&found.parameters))
        .flatten()
        .map(|&index| tokens.starts[index])
        .collect();
    nodes.iter().map(|node| marked.contains(&node.start_byte())).collect()
}

/// Returns the comments of a PowerShell source, with the help blocks and the comments of parameters as doc comments.
/// `places` says which places of the file contain help.
///
/// The tokenizer of PowerShell ends a block comment at the first `#>`, also after a backtick.
/// The grammar reads a backtick in a block comment as an escape, so a `#>` after one does not end the comment there.
/// The extraction then parses a copy of the source where such a backtick is a blank.
/// The copy preserves every byte in its place.
/// A backtick before `#>` that is in no block comment stays as it is.
pub(super) fn pieces(text: &str, places: Places) -> Vec<Piece<'_>> {
    let compiled_grammar = compiled_grammar_of(Language::PowerShell);
    let mut source = text.as_bytes().to_vec();
    for at in text.match_indices("`#>").map(|(at, _)| at) {
        source[at] = b' ';
        let ends_a_comment =
            parse_tree(Language::PowerShell, &compiled_grammar.language, &source).is_some_and(|tree| {
                comment_nodes(tree.root_node(), Language::PowerShell, compiled_grammar.query.as_ref(), &source)
                    .iter()
                    .any(|node| node.end_byte() == at + 3 && source[node.start_byte()..].starts_with(b"<#"))
            });
        if !ends_a_comment {
            source[at] = b'`';
        }
    }
    let Some(tree) = parse_tree(Language::PowerShell, &compiled_grammar.language, &source) else {
        return Vec::new();
    };
    let root = tree.root_node();
    let mut nodes = comment_nodes(root, Language::PowerShell, compiled_grammar.query.as_ref(), &source);
    nodes.retain(|node| !false_comment(*node, text));
    let marks = help_marks(root, text, &nodes, places);
    nodes
        .iter()
        .zip(marks)
        .filter_map(|(&node, mark)| {
            let mut item = piece(Language::PowerShell, text, node, &nodes, ByteOffset::ZERO)?;
            item.is_doc_by_position = mark;
            Some(item)
        })
        .collect()
}
