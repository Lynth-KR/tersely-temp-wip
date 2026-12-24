// SPDX-License-Identifier: MIT
//! This module finds comments with Tree-sitter.
//! Each thread has its own parser and query cursor.
//! All threads share the query of each grammar.

use std::cell::RefCell;
use std::cmp::Reverse;

use tree_sitter::{Language as TreeSitterLanguage, Node, Parser, Query, QueryCursor, Range, StreamingIterator, Tree};

use super::{CommentForm, DocValuePosition, Piece};
use crate::parse::language::{Language, LineCommentKind, compiled_grammar_of, lua_long_bracket_equal_sign_count};
use crate::text::position::{ByteInLine, ByteOffset, LineNumber, SourceFile, raw_byte_range};

struct TsThreadState {
    parser: Parser,
    last_language: Option<Language>,
    cursor: QueryCursor,
}

impl TsThreadState {
    fn new() -> Self {
        Self { parser: Parser::new(), last_language: None, cursor: QueryCursor::new() }
    }
}

thread_local! {
    static TS_STATE: RefCell<TsThreadState> = RefCell::new(TsThreadState::new());
}

pub(super) fn parse_tree(language: Language, grammar: &TreeSitterLanguage, source_bytes: &[u8]) -> Option<Tree> {
    TS_STATE.with(|cell| {
        let mut state = cell.borrow_mut();
        if state.last_language != Some(language) {
            state.parser.set_language(grammar).ok()?;
            state.last_language = Some(language);
        }
        state.parser.parse(source_bytes, None)
    })
}

/// Returns the tree of the bytes of `source_bytes` in `ranges` only, which the grammar of `language` reads as one text.
/// The nodes retain the places of the whole source.
pub(super) fn parse_ranges(language: Language, source_bytes: &[u8], ranges: &[Range]) -> Option<Tree> {
    if ranges.is_empty() {
        return None;
    }
    let compiled_grammar = compiled_grammar_of(language);
    TS_STATE.with(|cell| {
        let mut state = cell.borrow_mut();
        if state.last_language != Some(language) {
            state.parser.set_language(&compiled_grammar.language).ok()?;
            state.last_language = Some(language);
        }
        state.parser.set_included_ranges(ranges).ok()?;
        let tree = state.parser.parse(source_bytes, None);
        // The next parse of the thread reads the whole source again.
        state.parser.set_included_ranges(&[]).ok()?;
        tree
    })
}

pub(super) fn is_comment_node(node: Node<'_>, language: Language) -> bool {
    // The error recovery of tree-sitter inserts a missing node without source text, so such a node contains no comment.
    if node.is_missing() {
        return false;
    }
    let kind = node.kind();
    let rules = language.comment_node_rules();
    (node.is_extra() || rules.allows_in_tree(kind)) && rules.is_comment_kind(kind)
}

pub(super) fn comment_nodes<'t>(
    root: Node<'t>,
    language: Language,
    query: Option<&Query>,
    source_bytes: &[u8],
) -> Vec<Node<'t>> {
    if let Some(q) = query {
        let mut captures = Vec::new();
        let exceeded = TS_STATE.with(|cell| {
            let cursor = &mut cell.borrow_mut().cursor;
            let mut iter = cursor.captures(q, root, source_bytes);
            while let Some((mat, idx)) = iter.next() {
                if let Some(cap) = mat.captures().get(*idx) {
                    captures.push(cap.node);
                }
            }
            cursor.did_exceed_match_limit()
        });
        // The query misses comments when it exceeds its match limit, so a walk of the whole tree finds them then.
        if !exceeded {
            // The outer node of a nested comment appears first, so the filter drops the inner node and no text repeats.
            captures.sort_by_key(|n| (n.start_byte(), Reverse(n.end_byte())));
            let mut nodes = Vec::new();
            let mut end = 0usize;
            for node in captures {
                if node.start_byte() >= end && is_comment_node(node, language) {
                    end = node.end_byte();
                    nodes.push(node);
                }
            }
            return nodes;
        }
    }
    let mut nodes = Vec::new();
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        if is_comment_node(node, language) {
            nodes.push(node);
        } else {
            let count = node.child_count();
            for i in (0..count).rev() {
                if let Some(child) = node.child(i) {
                    stack.push(child);
                }
            }
        }
    }
    nodes
}

/// Reports whether the byte `pos` occurs in one of `nodes`.
/// The nodes are comments in the order of the source, with no overlap.
pub(super) fn is_in_comment(nodes: &[Node<'_>], pos: usize) -> bool {
    let after = nodes.partition_point(|node| node.start_byte() <= pos);
    after > 0 && nodes[after - 1].end_byte() > pos
}

/// Reports whether ESLint 9.39.1 reads a comment of `no-fallthrough` at the place of the comment `node`.
/// `getFallthroughComment` in `no-fallthrough.js` reads the last comment before the next `case` or `default`.
/// When the body of a case is one block, it also reads the last comment before the `}` of that block.
/// ESLint reads such a comment only when the case falls through, but the text at the place is a directive either way.
/// So the function checks the place alone, and not the paths of the code.
pub(super) fn is_case_end(node: Node<'_>) -> bool {
    let Some(next) = next_token(node) else {
        return false;
    };
    let Some(parent) = next.parent() else {
        return false;
    };
    let is_case = |node: Node<'_>| matches!(node.kind(), "switch_case" | "switch_default");
    match next.kind() {
        "case" | "default" => is_case(parent) && parent.child(0) == Some(next),
        "}" => {
            parent.kind() == "statement_block"
                && parent.parent().is_some_and(|case| {
                    let mut cursor = case.walk();
                    let body: Vec<Node<'_>> = case.children_by_field_name("body", &mut cursor).collect();
                    is_case(case) && body == [parent]
                })
        }
        _ => false,
    }
}

/// Reports whether Checkstyle 10.26.1 reads a comment of `FallThrough` at the place of the comment `node`.
/// `hasReliefComment` in `FallThroughCheck.java` reads the last comment before the next `case` or `default`.
/// It also reads the comments before that one on the same line.
/// This function does not accept those earlier comments.
/// A `case` with an arrow never falls through, so a comment before it is not at such a place.
/// The function checks the place alone, as `is_case_end` does.
fn precedes_java_case(node: Node<'_>) -> bool {
    next_token(node).is_some_and(|next| {
        matches!(next.kind(), "case" | "default")
            && next.parent().is_some_and(|label| {
                label.kind() == "switch_label"
                    && label.parent().is_some_and(|group| group.kind() == "switch_block_statement_group")
            })
    })
}

/// Returns the first token after `node`, or `None` at the end of the tree.
/// The returned token can be a comment.
fn next_token(node: Node<'_>) -> Option<Node<'_>> {
    let mut current = node;
    loop {
        if let Some(sibling) = current.next_sibling() {
            let mut token = sibling;
            while let Some(first) = token.child(0) {
                token = first;
            }
            return Some(token);
        }
        current = current.parent()?;
    }
}

/// Returns the piece of the comment `node` of a grammar of `language`.
/// Its text extends from the first byte of the node to the last byte of the node, without the line end.
/// A byte before the node on its line is code when it is not a blank and is in no other comment node.
/// The text before the node is code when it contains such a byte.
/// The bytes before `code_start` are not code.
/// It returns `None` when no delimiter of the comment syntax of `language` opens the node.
/// The extraction does not know the comment syntax of such a node.
/// So it reads no text of the node.
pub(super) fn piece<'a>(
    language: Language,
    text: &'a str,
    node: Node<'_>,
    comment_nodes: &[Node<'_>],
    code_start: ByteOffset<SourceFile>,
) -> Option<Piece<'a>> {
    piece_at(
        language,
        text,
        ByteOffset::new(node.start_byte())..ByteOffset::new(node.end_byte()),
        LineNumber::of_index(node.start_position().row),
        comment_nodes,
        code_start,
    )
}

/// Returns the piece of `node` with the form `form`, which the caller knows, such as the form of a docstring.
pub(super) fn piece_of_form<'a>(
    form: CommentForm,
    text: &'a str,
    node: Node<'_>,
    comment_nodes: &[Node<'_>],
    code_start: ByteOffset<SourceFile>,
) -> Piece<'a> {
    piece_of_form_at(
        form,
        text,
        ByteOffset::new(node.start_byte())..ByteOffset::new(node.end_byte()),
        LineNumber::of_index(node.start_position().row),
        comment_nodes,
        code_start,
    )
}

/// Returns the piece of the comment at `range` of `text`, as `piece` returns the piece of a node.
fn piece_at<'a>(
    language: Language,
    text: &'a str,
    range: std::ops::Range<ByteOffset<SourceFile>>,
    line_number: LineNumber,
    comment_nodes: &[Node<'_>],
    code_start: ByteOffset<SourceFile>,
) -> Option<Piece<'a>> {
    let piece_text = text[raw_byte_range(&range)].trim_end_matches(['\r', '\n']);
    let form = CommentForm::of_piece(language, piece_text);
    #[cfg(test)]
    assert!(form.is_some(), "no delimiter of the comment syntax of {language:?} opens the comment {piece_text:?}");
    Some(piece_of_form_at(form?, text, range, line_number, comment_nodes, code_start))
}

fn piece_of_form_at<'a>(
    form: CommentForm,
    text: &'a str,
    range: std::ops::Range<ByteOffset<SourceFile>>,
    line_number: LineNumber,
    comment_nodes: &[Node<'_>],
    code_start: ByteOffset<SourceFile>,
) -> Piece<'a> {
    let start = range.start.get();
    let line_start = text[..start].rfind('\n').map_or(0, |at| at + 1);
    let follows_code = text[line_start..start].char_indices().any(|(offset_in_line, ch)| {
        let offset = line_start + offset_in_line;
        offset >= code_start.get() && !ch.is_whitespace() && !is_in_comment(comment_nodes, offset)
    });
    Piece {
        line: line_number,
        start: ByteInLine::new(start - line_start),
        text: text[raw_byte_range(&range)].trim_end_matches(['\r', '\n']),
        form,
        follows_code,
        split: None,
        doc_value_position: DocValuePosition::None,
        is_doc_by_position: false,
        ends_switch_case: false,
    }
}

/// Reports whether `node` is a Lua line comment that crosses a newline because of a `tree-sitter-lua` 0.5.0 defect.
fn is_spanning_lua_line_comment(node: Node<'_>, source: &[u8]) -> bool {
    let Some(bytes) = source.get(node.start_byte()..node.end_byte()) else {
        return false;
    };
    let Ok(node_text) = std::str::from_utf8(bytes) else {
        return false;
    };
    let trimmed_text = node_text.trim_end_matches(['\r', '\n']);
    trimmed_text.starts_with("--")
        && lua_long_bracket_equal_sign_count(trimmed_text).is_none()
        && trimmed_text.contains('\n')
}

/// This struct is the first line of a Lua line comment whose node also contains the lines below it.
struct SeparatedLineComment {
    number: LineNumber,
    range: std::ops::Range<ByteOffset<SourceFile>>,
}

/// Replaces the first line of each spanning comment in `nodes` with blanks in `source`, and returns those lines.
/// `source` has the byte length of `text`.
fn blank_spanning_comments(text: &str, nodes: &[Node<'_>], source: &mut [u8]) -> Vec<SeparatedLineComment> {
    let mut separated_comments = Vec::new();
    for &node in nodes {
        if !is_spanning_lua_line_comment(node, source) {
            continue;
        }
        let start = node.start_byte();
        let Some(newline_offset) = text[start..node.end_byte()].find('\n') else {
            continue;
        };
        let newline_start = start + newline_offset;
        let line_end = start + text[start..newline_start].trim_end_matches('\r').len();
        separated_comments.push(SeparatedLineComment {
            number: LineNumber::of_index(node.start_position().row),
            range: ByteOffset::new(start)..ByteOffset::new(line_end),
        });
        source[start..line_end].fill(b' ');
    }
    separated_comments
}

/// Returns the comments of a Lua source.
///
/// In `tree-sitter-lua` 0.5.0, the line comment rule in `grammar.js` omits `token.immediate` before its content token.
/// Its external scanner in `src/scanner.c` skips whitespace, including newlines, before scanning `BLOCK_COMMENT_START`.
/// When an empty `--` precedes a `--[=*[` block comment across whitespace, the parser nests the block comment inside
/// the line comment node.
/// The outer node then opens with `--` and crosses a newline.
/// Such a node breaks the line-comment invariant downstream.
///
/// When such a node appears, this function records its first line as a separate piece.
/// It replaces the bytes of that first line with ASCII spaces in a copy of the source.
/// This replacement preserves every byte position.
/// It parses that copy again until no line comment crosses a newline.
/// Then it combines the separated lines with the remaining comments.
pub(super) fn lua_pieces(text: &str) -> Vec<Piece<'_>> {
    let compiled_grammar = compiled_grammar_of(Language::Lua);
    let Some(tree) = parse_tree(Language::Lua, &compiled_grammar.language, text.as_bytes()) else {
        return Vec::new();
    };
    let initial_nodes =
        comment_nodes(tree.root_node(), Language::Lua, compiled_grammar.query.as_ref(), text.as_bytes());
    // A file without such a node needs neither the copy of the source nor the second parse.
    if !initial_nodes.iter().any(|&node| is_spanning_lua_line_comment(node, text.as_bytes())) {
        return initial_nodes
            .iter()
            .filter_map(|&node| piece(Language::Lua, text, node, &initial_nodes, ByteOffset::ZERO))
            .collect();
    }

    let mut source = text.as_bytes().to_vec();
    let mut separated_comments = blank_spanning_comments(text, &initial_nodes, &mut source);
    loop {
        let Some(reparsed_tree) = parse_tree(Language::Lua, &compiled_grammar.language, &source) else {
            return Vec::new();
        };
        let current_nodes =
            comment_nodes(reparsed_tree.root_node(), Language::Lua, compiled_grammar.query.as_ref(), &source);
        let newly_separated_comments = blank_spanning_comments(text, &current_nodes, &mut source);
        if newly_separated_comments.is_empty() {
            let mut pieces: Vec<Piece<'_>> = current_nodes
                .iter()
                .filter_map(|&node| piece(Language::Lua, text, node, &current_nodes, ByteOffset::ZERO))
                .collect();
            pieces.extend(separated_comments.into_iter().filter_map(|comment| {
                piece_at(Language::Lua, text, comment.range, comment.number, &current_nodes, ByteOffset::ZERO)
            }));
            return pieces;
        }
        separated_comments.extend(newly_separated_comments);
    }
}

pub(super) fn treesitter_pieces(text: &str, language: Language) -> Vec<Piece<'_>> {
    let compiled_grammar = compiled_grammar_of(language);
    let source_bytes = text.as_bytes();
    let Some(tree) = parse_tree(language, &compiled_grammar.language, source_bytes) else {
        return Vec::new();
    };
    let root = tree.root_node();
    let nodes = comment_nodes(root, language, compiled_grammar.query.as_ref(), source_bytes);
    let mut pieces: Vec<Piece<'_>> = nodes
        .iter()
        .filter_map(|&node| {
            let mut comment_piece = piece(language, text, node, &nodes, ByteOffset::ZERO)?;
            let is_eslint_language = matches!(language, Language::JavaScript | Language::TypeScript | Language::Tsx);
            comment_piece.ends_switch_case =
                is_eslint_language && is_case_end(node) || language == Language::Java && precedes_java_case(node);
            Some(comment_piece)
        })
        .collect();
    if language == Language::Swift {
        pieces.extend(swift_leading_slashes(text, &nodes));
    }
    pieces
}

/// Returns the `//` comments before the first token of a Swift source that receive no comment node from the grammar.
/// `tree-sitter-swift` reads `//*` and `///*` there as an operator.
/// So a banner such as `//*****` and a doc line such as `///* x` have no node.
/// The lines around them have nodes.
/// The scan covers the lines that contain only blanks, `//` comments and comment nodes, up to the first line of code.
/// It skips a shebang on the first line.
/// It treats each `//` that no comment node covers as a line comment, as the scanner of plain comments does.
fn swift_leading_slashes<'a>(text: &'a str, nodes: &[Node<'_>]) -> Vec<Piece<'a>> {
    let node_end =
        |at: usize| nodes.iter().find(|node| node.start_byte() <= at && at < node.end_byte()).map(Node::end_byte);
    let mut pieces = Vec::new();
    let mut offset = 0;
    for (row, line) in text.split_inclusive('\n').enumerate() {
        let start = offset;
        offset += line.len();
        let line = line.trim_end_matches(['\r', '\n']);
        if row == 0 && line.trim_start_matches([' ', '\t']).starts_with("#!") {
            continue;
        }
        // A comment node can precede the `//` on its line, as in `/* c */ //* x`.
        let mut column = 0;
        while column < line.len() {
            if line[column..].starts_with([' ', '\t']) {
                column += 1;
            } else if let Some(end) = node_end(start + column) {
                column = end.saturating_sub(start).max(column + 1);
            } else {
                break;
            }
        }
        let Some(rest) = line.get(column..).filter(|rest| !rest.is_empty()) else {
            continue;
        };
        if !rest.starts_with("//") {
            break;
        }
        pieces.push(Piece {
            line: LineNumber::of_index(row),
            start: ByteInLine::new(column),
            text: rest,
            form: CommentForm::Line(LineCommentKind::SlashSlash),
            follows_code: false,
            split: None,
            doc_value_position: DocValuePosition::None,
            is_doc_by_position: false,
            ends_switch_case: false,
        });
    }
    pieces
}
