// SPDX-License-Identifier: MIT
//! Extracts comments and Python docstrings with thread-local Tree-sitter parsers and queries.

use std::cell::RefCell;
use std::cmp::Reverse;
use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use regex::Regex;
use tree_sitter::{Language as TsLanguage, Node, Parser, Query, QueryCursor, StreamingIterator, Tree};

use crate::document::splitlines;

use super::delimiters::{split_line_comment, strip_comment_delimiters};
use super::languages::{Language, ts_entry_of};
use super::{Comment, DOCSTRING};

const RUST_OUTER_DOC: &[&str] = &["line_outer_doc_comment", "block_outer_doc_comment"];

fn docstring_quotes_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r#"[rRbBuU]?(?:"""|''')"#))
}

fn metadata_start_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"\A# /// [a-zA-Z0-9-]+\z"))
}

fn metadata_line_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"\A#(?: .*)?\z"))
}

struct TsThreadState {
    parser: Parser,
    last_lang: Option<Language>,
    cursor: QueryCursor,
}

impl TsThreadState {
    fn new() -> Self {
        Self { parser: Parser::new(), last_lang: None, cursor: QueryCursor::new() }
    }
}

thread_local! {
    static TS_STATE: RefCell<TsThreadState> = RefCell::new(TsThreadState::new());
}

fn parse_tree(lang_key: Language, language: &TsLanguage, src: &[u8]) -> Option<Tree> {
    TS_STATE.with(|cell| {
        let mut state = cell.borrow_mut();
        if state.last_lang != Some(lang_key) {
            state.last_lang = None;
            state.parser.set_language(language).ok()?;
            state.last_lang = Some(lang_key);
        }
        state.parser.parse(src, None)
    })
}

/// Reports whether `node` is an extra comment node or a Rust outer doc comment.
pub(crate) fn is_comment_node(node: Node<'_>) -> bool {
    let kind = node.kind();
    (node.is_extra() && kind.contains("comment")) || RUST_OUTER_DOC.contains(&kind)
}

fn comment_nodes<'t>(root: Node<'t>, query: Option<&Query>, src: &[u8]) -> Vec<Node<'t>> {
    if let Some(q) = query {
        let mut captures = Vec::new();
        let exceeded = TS_STATE.with(|cell| {
            let cursor = &mut cell.borrow_mut().cursor;
            let mut iter = cursor.captures(q, root, src);
            while let Some((mat, idx)) = iter.next() {
                if let Some(cap) = mat.captures().get(*idx) {
                    captures.push(cap.node);
                }
            }
            cursor.did_exceed_match_limit()
        });
        if !exceeded {
            captures.sort_by_key(|n| (n.start_byte(), Reverse(n.end_byte())));
            let mut nodes = Vec::new();
            let mut end = 0usize;
            for node in captures {
                if node.start_byte() >= end && is_comment_node(node) {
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
        if is_comment_node(node) {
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

fn mark_script_metadata(lines: &[&str], found: &mut BTreeMap<usize, Comment>) {
    let start_re = metadata_start_regex();
    let line_re = metadata_line_regex();
    let mut start: Option<usize> = None;
    for (index, &line) in lines.iter().enumerate() {
        if let Some(begin) = start {
            if line == "# ///" {
                for number in (begin + 1)..=(index + 1) {
                    if let Some(comment) = found.get_mut(&number) {
                        comment.code = true;
                    }
                }
                start = None;
            } else if !line_re.is_match(line) {
                start = None;
            }
        } else if start_re.is_match(line) {
            start = Some(index);
        }
    }
}

pub(crate) fn first_non_extra_named_child(node: Node<'_>) -> Option<Node<'_>> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor).find(|child| !child.is_extra())
}

fn sole_non_extra_named_child(node: Node<'_>) -> Option<Node<'_>> {
    let mut cursor = node.walk();
    let mut iter = node.named_children(&mut cursor).filter(|child| !child.is_extra());
    let first = iter.next()?;
    if iter.next().is_some() {
        return None;
    }
    Some(first)
}

fn is_plain_python_string(node: Node<'_>, src: &[u8]) -> bool {
    match node.kind() {
        "string" => {
            let mut cursor = node.walk();
            let Some(start) = node.named_children(&mut cursor).find(|c| c.kind() == "string_start") else {
                return false;
            };
            let bytes = &src[start.start_byte()..start.end_byte()];
            !bytes.iter().any(|b| matches!(b.to_ascii_lowercase(), b'b' | b'f' | b't'))
        }
        "concatenated_string" => {
            let mut cursor = node.walk();
            let mut has_part = false;
            for child in node.named_children(&mut cursor) {
                if child.is_extra() {
                    continue;
                }
                if child.kind() != "string" || !is_plain_python_string(child, src) {
                    return false;
                }
                has_part = true;
            }
            has_part
        }
        _ => false,
    }
}

fn cgo_preamble(root: Node<'_>, nodes: &[Node<'_>], src: &[u8]) -> BTreeSet<usize> {
    let mut targets = Vec::new();
    let mut root_cursor = root.walk();
    for decl in root.children(&mut root_cursor) {
        if decl.kind() != "import_declaration" {
            continue;
        }
        let mut decl_cursor = decl.walk();
        let group = decl.children(&mut decl_cursor).find(|child| child.kind() == "import_spec_list").unwrap_or(decl);
        let mut group_cursor = group.walk();
        let specs: Vec<Node<'_>> =
            group.children(&mut group_cursor).filter(|child| child.kind() == "import_spec").collect();
        for &spec in &specs {
            if let Some(path) = spec.child_by_field_name("path")
                && &src[path.start_byte()..path.end_byte()] == b"\"C\""
            {
                targets.push(spec);
                if specs.len() == 1 {
                    targets.push(decl);
                }
            }
        }
    }
    let mut found = BTreeSet::new();
    for target in targets {
        let mut line = target.start_position().row;
        for &node in nodes.iter().filter(|node| node.end_position().row < target.start_position().row).rev() {
            let line_start = src[..node.start_byte()].iter().rposition(|&b| b == b'\n').map_or(0, |pos| pos + 1);
            let before = &src[line_start..node.start_byte()];
            let has_code_before = before.iter().any(|&b| !matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c));
            if node.end_position().row + 1 < line || has_code_before {
                break;
            }
            found.insert(node.start_byte());
            line = node.start_position().row;
        }
    }
    found
}

/// The source text of a comment node and where it sits.
struct Placement<'a> {
    /// The text of the node without its line ending.
    raw: &'a str,
    row: usize,
    after_code: bool,
    /// The character column of the node when code comes before it on its line, and 0 otherwise.
    column: usize,
}

/// Returns the text of `node` and its place on a line of `lines`, with `raw_text` as the owner of the text.
fn placement<'a>(raw_text: &'a str, lines: &[&str], node: Node<'_>) -> Placement<'a> {
    let row = node.start_position().row;
    let line_bytes = lines.get(row).map_or(&[][..], |s| s.as_bytes());
    let prefix = String::from_utf8_lossy(&line_bytes[..node.start_position().column.min(line_bytes.len())]);
    let after_code = !prefix.trim().is_empty();
    let column = if after_code { prefix.chars().count() } else { 0 };
    Placement { raw: raw_text.trim_end_matches(['\r', '\n']), row, after_code, column }
}

/// Returns each docstring of a Python tree as its statement and its string node.
/// A docstring is the first statement of a module, a class or a function when it is a plain string.
pub(crate) fn python_docstring_statements<'t>(root: Node<'t>, src: &[u8]) -> Vec<(Node<'t>, Node<'t>)> {
    let mut found = Vec::new();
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
            found.push((first, str_node));
        }
        let mut cursor = node.walk();
        let children: Vec<Node<'_>> = node.named_children(&mut cursor).filter(|child| !child.is_extra()).collect();
        for child in children.into_iter().rev() {
            stack.push(child);
        }
    }
    found
}

pub(super) fn python_comments(text: &str) -> BTreeMap<usize, Comment> {
    let mut found = BTreeMap::new();
    let src = text.as_bytes();
    let entry = ts_entry_of(Language::Python);
    let Some(tree) = parse_tree(Language::Python, &entry.language, src) else {
        return found;
    };
    let root = tree.root_node();
    if root.has_error() {
        return found;
    }
    let lines = splitlines(text);
    for node in comment_nodes(root, entry.query.as_ref(), src) {
        let raw_text = String::from_utf8_lossy(&src[node.start_byte()..node.end_byte()]);
        let place = placement(&raw_text, &lines, node);
        let (marker, text_part) = split_line_comment(place.raw, "#");
        found.insert(
            place.row + 1,
            Comment { text: text_part, marker, code: false, after_code: place.after_code, column: place.column },
        );
    }
    mark_script_metadata(&lines, &mut found);
    let quote_re = docstring_quotes_regex();
    for (_, str_node) in python_docstring_statements(root, src) {
        let start_row = str_node.start_position().row;
        let end_row = str_node.end_position().row;
        let col_bytes = str_node.start_position().column;
        let line_bytes = lines.get(start_row).map_or(&[][..], |s| s.as_bytes());
        let prefix = String::from_utf8_lossy(&line_bytes[..col_bytes.min(line_bytes.len())]);
        let col_offset = prefix.chars().count();
        for number in (start_row + 1)..=(end_row + 1) {
            if let Some(&line) = lines.get(number - 1) {
                let spaces = line.chars().take_while(|&c| c == ' ').count();
                let indent = col_offset.min(spaces);
                let cleaned = quote_re.replace_all(&line[indent..], "");
                found.insert(
                    number,
                    Comment {
                        text: cleaned.trim_end().to_string(),
                        marker: DOCSTRING.to_string(),
                        code: false,
                        after_code: false,
                        column: 0,
                    },
                );
            }
        }
    }
    found
}

pub(super) fn treesitter_comments(text: &str, lang: Language) -> BTreeMap<usize, Comment> {
    let mut found: BTreeMap<usize, Comment> = BTreeMap::new();
    let entry = ts_entry_of(lang);
    let src = text.as_bytes();
    let Some(tree) = parse_tree(lang, &entry.language, src) else {
        return found;
    };
    let root = tree.root_node();
    let mut nodes = comment_nodes(root, entry.query.as_ref(), src);
    if lang == Language::Go {
        let preamble = cgo_preamble(root, &nodes, src);
        nodes.retain(|node| !preamble.contains(&node.start_byte()));
    }
    let src_lines = splitlines(text);
    for node in nodes {
        let raw_text = String::from_utf8_lossy(&src[node.start_byte()..node.end_byte()]);
        let place = placement(&raw_text, &src_lines, node);
        let (marker, parts) = strip_comment_delimiters(place.raw);
        for (offset, part) in parts.into_iter().enumerate() {
            let line_no = place.row + 1 + offset;
            let is_after_code = offset == 0 && place.after_code;
            match found.entry(line_no) {
                Entry::Occupied(mut slot) => {
                    let prev = slot.get_mut();
                    if !part.is_empty() {
                        prev.text = format!("{} {}", prev.text, part).trim().to_string();
                    }
                    prev.code = false;
                }
                Entry::Vacant(slot) => {
                    slot.insert(Comment {
                        text: part,
                        marker: marker.clone(),
                        code: false,
                        after_code: is_after_code,
                        column: if is_after_code { place.column } else { 0 },
                    });
                }
            }
        }
    }
    found
}
