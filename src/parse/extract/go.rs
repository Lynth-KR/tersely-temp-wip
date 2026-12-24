// SPDX-License-Identifier: MIT
//! This module extracts Go comments, doc-comment positions, and package context.
//! It excludes the cgo preambles from the comments.

use tree_sitter::Node;

use super::treesitter::{comment_nodes, is_in_comment, parse_tree, piece};
use super::{GoContext, GoImport, Piece, unquote};
use crate::parse::language::{Language, compiled_grammar_of};
use crate::text::position::{ByteOffset, LineNumber};

/// Reports whether `b` is a blank that `skipWhitespace` of `go/scanner/scanner.go` (Go 1.27.4) skips.
fn is_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r')
}

/// Returns the length of the byte order mark that starts `source_bytes`, or 0.
/// `go/scanner/scanner.go:157-158` skips it, so it is not code.
/// So a comment on the first line of a file with a byte order mark is not a comment after code.
/// So it can be a doc comment.
fn bom_len(source_bytes: &[u8]) -> usize {
    if source_bytes.starts_with(&[0xEF, 0xBB, 0xBF]) { 3 } else { 0 }
}

/// Returns the indexes in `nodes` of the lead comment of `target`.
/// The group ends on the line before `target`, with each comment at most one line after the one before it.
/// Any non-whitespace token between comments or before `target` breaks the group (`go/parser/parser.go:207-270`).
/// A comment after non-comment code on its first line cannot belong to the lead comment.
fn lead_comments(nodes: &[Node<'_>], source_bytes: &[u8], target: Node<'_>) -> Vec<usize> {
    let mut found = Vec::new();
    let mut next_start = target.start_byte();
    let mut line = target.start_position().row;
    let bom = bom_len(source_bytes);
    // The comments that end after the start of `target` appear last, so the search starts before them.
    let before = nodes.partition_point(|node| node.end_byte() <= target.start_byte());
    for at in (0..before).rev() {
        let node = nodes[at];
        if node.end_byte() > next_start || !source_bytes[node.end_byte()..next_start].iter().all(|&b| is_space(b)) {
            break;
        }
        let line_start = source_bytes[..node.start_byte()].iter().rposition(|&b| b == b'\n').map_or(0, |pos| pos + 1);
        let has_code_before = (line_start..node.start_byte())
            .any(|pos| pos >= bom && !is_space(source_bytes[pos]) && !is_in_comment(nodes, pos));
        let is_on_target_line = node.end_position().row == target.start_position().row;
        if is_on_target_line || node.end_position().row + 1 < line || has_code_before {
            break;
        }
        found.push(at);
        next_start = node.start_byte();
        line = node.start_position().row;
    }
    found
}

/// Returns, for each of `nodes`, whether it belongs to the preamble comment of a cgo import.
/// `cmd/cgo/ast.go` (`ParseGo`) uses the doc comment of the spec `import "C"` as the preamble.
/// It uses the doc comment of the declaration instead only when the spec has none and is the only spec.
fn cgo_preamble(root: Node<'_>, nodes: &[Node<'_>], source_bytes: &[u8]) -> Vec<bool> {
    let mut found = vec![false; nodes.len()];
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
                && &source_bytes[path.start_byte()..path.end_byte()] == b"\"C\""
            {
                let mut lead = lead_comments(nodes, source_bytes, spec);
                if lead.is_empty() && specs.len() == 1 {
                    lead = lead_comments(nodes, source_bytes, decl);
                }
                for at in lead {
                    found[at] = true;
                }
            }
        }
    }
    found
}

/// Reports, for each of `nodes`, whether the comment belongs to a top-level Go declaration.
/// The page "Go Doc Comments" defines doc comments as those right before top-level package, const, func, type and var
/// declarations.
/// It names per-field comments and the end-of-line comments of constants as places that explain them (Types, Consts).
/// It does not call them doc comments, and a spec in a group is not a top-level declaration.
/// So the page says that the comment of a type spec in a parenthesized `type` group is not a doc comment.
/// `readType` in `go/doc/reader.go` (go1.27.4) treats that comment as the doc of the type.
/// The guide is right and the tool patches around it, so the reader follows the page and reads that comment as plain.
fn doc_marks(root: Node<'_>, nodes: &[Node<'_>], source_bytes: &[u8]) -> Vec<bool> {
    let mut found = vec![false; nodes.len()];
    let mut mark = |target: Node<'_>| {
        for at in lead_comments(nodes, source_bytes, target) {
            found[at] = true;
        }
    };
    let mut cursor = root.walk();
    for decl in root.children(&mut cursor) {
        match decl.kind() {
            "package_clause"
            | "function_declaration"
            | "method_declaration"
            | "const_declaration"
            | "var_declaration"
            | "type_declaration" => mark(decl),
            _ => {}
        }
    }
    found
}

/// Returns the comments of a Go source, excluding cgo preambles and marking doc comments by position.
pub(super) fn pieces(text: &str) -> Vec<Piece<'_>> {
    let compiled_grammar = compiled_grammar_of(Language::Go);
    let source_bytes = text.as_bytes();
    let Some(tree) = parse_tree(Language::Go, &compiled_grammar.language, source_bytes) else {
        return Vec::new();
    };
    let root = tree.root_node();
    let mut nodes = comment_nodes(root, Language::Go, compiled_grammar.query.as_ref(), source_bytes);
    let preamble = cgo_preamble(root, &nodes, source_bytes);
    let mut retained = preamble.iter().map(|&inside| !inside);
    nodes.retain(|_| retained.next().unwrap_or(true));
    let marks = doc_marks(root, &nodes, source_bytes);
    let code_start = ByteOffset::new(bom_len(source_bytes));
    nodes
        .iter()
        .enumerate()
        .filter_map(|(at, &node)| {
            let mut item = piece(Language::Go, text, node, &nodes, code_start)?;
            item.is_doc_by_position = marks.get(at).copied().unwrap_or(false);
            Some(item)
        })
        .collect()
}

/// Returns the identifier texts of the `"name"` fields of `node`.
fn field_names(node: Node<'_>, text: &str) -> Vec<String> {
    let mut cursor = node.walk();
    node.children_by_field_name("name", &mut cursor)
        // `const_spec` of `tree-sitter-go` 0.25.0 wraps the field `name` around the list `a, b`.
        // So its commas have the field too.
        .filter(|name| name.kind() != ",")
        .filter_map(|name| text.get(name.byte_range()))
        .map(str::to_string)
        .collect()
}

/// Returns the package name, imports, and declared names of top-level declarations in the Go source `text`.
pub(super) fn context(text: &str) -> GoContext {
    let mut ctx = GoContext::default();
    let compiled_grammar = compiled_grammar_of(Language::Go);
    let Some(tree) = parse_tree(Language::Go, &compiled_grammar.language, text.as_bytes()) else {
        return ctx;
    };
    let root = tree.root_node();
    let mut cursor = root.walk();
    for decl in root.children(&mut cursor) {
        match decl.kind() {
            "package_clause" => {
                let mut decl_cursor = decl.walk();
                if let Some(id) = decl.named_children(&mut decl_cursor).find(|c| c.kind() == "package_identifier")
                    && let Some(name) = text.get(id.byte_range())
                {
                    ctx.package = Some(name.to_string());
                    ctx.declared
                        .entry(LineNumber::of_index(decl.start_position().row))
                        .or_insert_with(|| vec![name.to_string()]);
                }
            }
            "import_declaration" => {
                let mut decl_cursor = decl.walk();
                let group =
                    decl.children(&mut decl_cursor).find(|child| child.kind() == "import_spec_list").unwrap_or(decl);
                let mut group_cursor = group.walk();
                for spec in group.children(&mut group_cursor).filter(|child| child.kind() == "import_spec") {
                    let Some(path_node) = spec.child_by_field_name("path") else {
                        continue;
                    };
                    let Some(raw_path) = text.get(path_node.byte_range()) else {
                        continue;
                    };
                    let Some(path) = unquote::unquote(raw_path) else {
                        continue;
                    };
                    let name =
                        spec.child_by_field_name("name").and_then(|n| text.get(n.byte_range())).map(str::to_string);
                    ctx.imports.push(GoImport { name, path });
                }
            }
            "function_declaration" | "method_declaration" => {
                let names = field_names(decl, text);
                if !names.is_empty() {
                    ctx.declared.entry(LineNumber::of_index(decl.start_position().row)).or_insert(names);
                }
            }
            "const_declaration" => {
                let mut names = Vec::new();
                let mut decl_cursor = decl.walk();
                for child in decl.named_children(&mut decl_cursor) {
                    if child.kind() == "const_spec" {
                        names.extend(field_names(child, text));
                    }
                }
                if !names.is_empty() {
                    ctx.declared.entry(LineNumber::of_index(decl.start_position().row)).or_insert(names);
                }
            }
            "var_declaration" => {
                let mut names = Vec::new();
                let mut decl_cursor = decl.walk();
                for child in decl.named_children(&mut decl_cursor) {
                    match child.kind() {
                        "var_spec" => names.extend(field_names(child, text)),
                        "var_spec_list" => {
                            let mut list_cursor = child.walk();
                            for spec in child.named_children(&mut list_cursor) {
                                if spec.kind() == "var_spec" {
                                    names.extend(field_names(spec, text));
                                }
                            }
                        }
                        _ => {}
                    }
                }
                if !names.is_empty() {
                    ctx.declared.entry(LineNumber::of_index(decl.start_position().row)).or_insert(names);
                }
            }
            "type_declaration" => {
                let mut names = Vec::new();
                let mut decl_cursor = decl.walk();
                let children: Vec<Node<'_>> = decl.children(&mut decl_cursor).collect();
                for child in children {
                    if matches!(child.kind(), "type_spec" | "type_alias") {
                        names.extend(field_names(child, text));
                    }
                }
                if !names.is_empty() {
                    ctx.declared.entry(LineNumber::of_index(decl.start_position().row)).or_insert(names);
                }
            }
            _ => {}
        }
    }
    ctx
}
