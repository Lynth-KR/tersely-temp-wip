// SPDX-License-Identifier: MIT AND ISC
//! This module finds the docstrings that Griffe 2.4.1 extracts from a Python file.
//! The styles `mkdocstrings-*` read those docstrings.
//!
//! The visitor of Griffe walks the tree of `ast` and assigns a docstring to each module, class and function there.
//! It walks the body of a function only for the method `__init__` of a class.
//! So a class or a function in the body of any other function receives no docstring.
//! The visitor also assigns a docstring to a variable, from the string right after an assignment (`handle_attribute`)
//! or right after a `type` statement (`visit_typealias`).
//! Griffe reads no `#:` comment and no additional docstring, so the docstrings differ from those of
//! `VariableCommentPicker` in Sphinx (`python.rs`).

use std::collections::BTreeSet;

use tree_sitter::Node;

use super::DocstringKind;
use super::python::{
    assignment_of, assignment_targets, clause_statements, is_string_constant, sole_non_extra_named_child,
    statement_string,
};

/// This enum is the object that `Visitor.current` names while the visitor walks a body.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Current {
    Module,
    Class,
    /// This variant is the method `__init__` of a class.
    /// It is the only function whose body the visitor walks (`handle_function`).
    Init,
}

struct Visit<'s, 't> {
    source_bytes: &'s [u8],
    found: Vec<(Node<'t>, DocstringKind)>,
    /// This contains the names of the members of each object that the visitor is in, the innermost last.
    /// `__init__` adds the members of its class.
    members: Vec<BTreeSet<String>>,
}

/// Returns each docstring of a Python tree as its string node.
/// Every docstring is `DocstringKind::Item`, because Griffe parses each one the same way, whatever it documents.
pub(super) fn docstrings<'t>(root: Node<'t>, source_bytes: &[u8]) -> Vec<(Node<'t>, DocstringKind)> {
    let mut visit = Visit { source_bytes, found: Vec::new(), members: vec![BTreeSet::new()] };
    let statements = children(root);
    visit.first_string(&statements);
    visit.block(&statements, None, Current::Module, false);
    visit.found
}

fn children(node: Node<'_>) -> Vec<Node<'_>> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor).filter(|child| !child.is_extra()).collect()
}

impl<'t> Visit<'_, 't> {
    /// Returns the string constant of the statement `stmt`, which `get_docstring` accepts.
    fn string_of(&self, stmt: Node<'t>) -> Option<Node<'t>> {
        statement_string(stmt).filter(|string| is_string_constant(*string, self.source_bytes))
    }

    fn push(&mut self, string: Node<'t>) {
        if !self.found.iter().any(|(node, _)| node.id() == string.id()) {
            self.found.push((string, DocstringKind::Item));
        }
    }

    /// Records the first statement of a body as a docstring when it is a string constant.
    /// This is `get_docstring` without `strict`, for a module, a class and a function.
    fn first_string(&mut self, statements: &[Node<'t>]) {
        if let Some(string) = statements.first().and_then(|&stmt| self.string_of(stmt)) {
            self.push(string);
        }
    }

    /// Records `next` as a docstring when it is a string constant, as `get_docstring` with `strict` does.
    fn owner(&mut self, next: Option<Node<'t>>) {
        if let Some(string) = next.and_then(|stmt| self.string_of(stmt)) {
            self.push(string);
        }
    }

    /// Visits the statements of one block.
    /// `following` is what `ast_next` returns for the last statement of the block.
    /// `ast_children` yields the fields of the parent in turn.
    /// So the node after the block can be the first statement of the next block of the same statement.
    /// `branch` indicates whether the parent of the statements is an `If` or an `ExceptHandler` of `ast`.
    fn block(&mut self, statements: &[Node<'t>], following: Option<Node<'t>>, current: Current, branch: bool) {
        for (index, &stmt) in statements.iter().enumerate() {
            let next = statements.get(index + 1).copied().or(following);
            self.statement(stmt, next, current, branch);
        }
    }

    /// Adds `name` to the members of the object that the visitor is in, as `set_member` does.
    fn member(&mut self, name: String) {
        if let Some(members) = self.members.last_mut() {
            members.insert(name);
        }
    }

    /// Adds the names that an import binds, as `visit_import` and `visit_importfrom` do.
    /// `import a.b` binds `a`, and an alias binds its own name.
    fn imports(&mut self, stmt: Node<'t>) {
        let mut cursor = stmt.walk();
        let names: Vec<Node<'t>> = stmt.children_by_field_name("name", &mut cursor).collect();
        for name in names {
            let text = |node: Node<'_>| String::from_utf8_lossy(&self.source_bytes[node.byte_range()]).into_owned();
            let bound = match name.kind() {
                "aliased_import" => name.child_by_field_name("alias").map(text),
                _ if stmt.kind() == "import_statement" => text(name).split('.').next().map(str::to_string),
                _ => Some(text(name)),
            };
            if let Some(bound) = bound {
                self.member(bound);
            }
        }
    }

    fn statement(&mut self, stmt: Node<'t>, next: Option<Node<'t>>, current: Current, branch: bool) {
        match stmt.kind() {
            "decorated_definition" => {
                if let Some(definition) = stmt.child_by_field_name("definition") {
                    self.definition(definition, current);
                }
            }
            "class_definition" | "function_definition" => self.definition(stmt, current),
            "type_alias_statement" => {
                if let Some(name) = stmt.child_by_field_name("left").and_then(|left| self.first_identifier(left)) {
                    self.member(name);
                }
                self.owner(next);
            }
            "import_statement" | "import_from_statement" => self.imports(stmt),
            "expression_statement" => {
                if let Some(assignment) = assignment_of(stmt)
                    && self.attribute(assignment, current, branch)
                {
                    self.owner(next);
                }
            }
            "if_statement" | "for_statement" | "while_statement" | "with_statement" | "try_statement"
            | "match_statement" => self.compound(stmt, current),
            _ => {}
        }
    }

    /// Visits a class or a function.
    /// A class walks its body, and a function walks it only as the method `__init__` of a class.
    /// So a function in another function yields its own docstring and no more.
    fn definition(&mut self, definition: Node<'t>, current: Current) {
        let name = definition.child_by_field_name("name").map(|name| &self.source_bytes[name.byte_range()]);
        if let Some(name) = name {
            self.member(String::from_utf8_lossy(name).into_owned());
        }
        let statements = clause_statements(definition);
        self.first_string(&statements);
        if definition.kind() == "class_definition" {
            self.members.push(BTreeSet::new());
            self.block(&statements, None, Current::Class, false);
            self.members.pop();
            return;
        }
        if current == Current::Class && name == Some(b"__init__") {
            self.block(&statements, None, Current::Init, false);
        }
    }

    /// Returns the first identifier in `node`, the name of a `type` statement.
    fn first_identifier(&self, node: Node<'t>) -> Option<String> {
        if node.kind() == "identifier" {
            return Some(String::from_utf8_lossy(&self.source_bytes[node.byte_range()]).into_owned());
        }
        let mut cursor = node.walk();
        let children: Vec<Node<'t>> = node.named_children(&mut cursor).collect();
        children.into_iter().find_map(|child| self.first_identifier(child))
    }

    /// Visits the blocks of a compound statement, which `generic_visit` walks.
    /// The fields of the node determine the order of the siblings:
    /// - `If` contains `body` and `orelse`, and an `elif` is an `If` inside `orelse`.
    ///   So the node after a block is the first statement of an `else` block, and an `elif` clause produces no string.
    /// - `For` and `While` contain `body` and `orelse`.
    /// - `Try` contains `body`, `handlers`, `orelse` and `finalbody`.
    ///   So the node after `body` is a handler when one exists, which is not a string.
    ///   Without a handler the node after `body` and the node after `orelse` are the first statement of `finalbody`.
    /// - A handler, a `with` block and a case end their parent, so nothing follows them.
    fn compound(&mut self, stmt: Node<'t>, current: Current) {
        let kids = children(stmt);
        let first = |clause: Node<'t>| clause_statements(clause).first().copied();
        let clauses = |kind: &str| -> Vec<Node<'t>> { kids.iter().copied().filter(|kid| kid.kind() == kind).collect() };
        match stmt.kind() {
            "if_statement" => {
                let alternatives: Vec<Node<'t>> =
                    kids.iter().copied().filter(|kid| matches!(kid.kind(), "elif_clause" | "else_clause")).collect();
                let mut owners = vec![stmt];
                owners.extend(&alternatives);
                for (index, owner) in owners.into_iter().enumerate() {
                    let following =
                        alternatives.get(index).filter(|next| next.kind() == "else_clause").and_then(|e| first(*e));
                    self.block(&clause_statements(owner), following, current, true);
                }
            }
            "for_statement" | "while_statement" => {
                let other = clauses("else_clause");
                self.block(&clause_statements(stmt), other.first().and_then(|clause| first(*clause)), current, false);
                for clause in other {
                    self.block(&clause_statements(clause), None, current, false);
                }
            }
            "with_statement" => self.block(&clause_statements(stmt), None, current, false),
            "match_statement" => {
                let Some(body) = stmt.child_by_field_name("body") else {
                    return;
                };
                for case in children(body).into_iter().filter(|case| case.kind() == "case_clause") {
                    self.block(&clause_statements(case), None, current, false);
                }
            }
            "try_statement" => {
                let handlers: Vec<Node<'t>> = kids
                    .iter()
                    .copied()
                    .filter(|kid| matches!(kid.kind(), "except_clause" | "except_group_clause"))
                    .collect();
                let orelse = clauses("else_clause");
                let finalbody = clauses("finally_clause");
                let at_end = finalbody.first().and_then(|clause| first(*clause));
                let after_body = if handlers.is_empty() { at_end } else { None };
                self.block(&clause_statements(stmt), after_body, current, false);
                for handler in handlers {
                    self.block(&clause_statements(handler), None, current, true);
                }
                for clause in orelse {
                    self.block(&clause_statements(clause), at_end, current, false);
                }
                for clause in finalbody {
                    self.block(&clause_statements(clause), None, current, false);
                }
            }
            _ => {}
        }
    }

    /// Reports whether `handle_attribute` assigns a variable of `assignment` the docstring after it, and adds the
    /// variables to the members.
    /// It accepts the assignment where `current` is a module or a class, and in `__init__` for the attributes `self.x`.
    /// A target that is neither a name nor an attribute causes `get_names` to raise `KeyError`.
    /// Then the assignment yields nothing.
    /// That applies to a tuple, a list, a subscript and a starred name.
    /// A name with a dot creates no member.
    /// The visitor retains the first of two members of one name.
    /// So a name that is already a member creates no member where the parent of the assignment is an `If`.
    /// The same applies where the parent is an `ExceptHandler`.
    /// `branch` indicates whether that parent is one of them.
    fn attribute(&mut self, assignment: Node<'t>, current: Current, branch: bool) -> bool {
        let Some(names) =
            assignment_targets(assignment).into_iter().map(|target| self.name_of(target)).collect::<Option<Vec<_>>>()
        else {
            return false;
        };
        let mut declared = false;
        for name in names {
            let member = match current {
                Current::Module | Current::Class => Some(name.as_str()),
                Current::Init => name.strip_prefix("self."),
            };
            let Some(member) = member.filter(|member| !member.contains('.')) else {
                continue;
            };
            if branch && self.members.last().is_some_and(|members| members.contains(member)) {
                continue;
            }
            declared = true;
            self.member(member.to_string());
        }
        declared
    }

    /// Returns the name that `get_name` of `assignments.py` returns for the target `node`, or none where it raises.
    /// It knows a name and an attribute of a name or of an attribute.
    /// A pair of parentheses around one of them produces the same node in `ast`.
    fn name_of(&self, node: Node<'t>) -> Option<String> {
        let text = |node: Node<'_>| String::from_utf8_lossy(&self.source_bytes[node.byte_range()]).into_owned();
        match node.kind() {
            "identifier" | "keyword_identifier" => Some(text(node)),
            "attribute" => {
                let object = self.name_of(node.child_by_field_name("object")?)?;
                Some(format!("{object}.{}", text(node.child_by_field_name("attribute")?)))
            }
            "parenthesized_expression" => self.name_of(sole_non_extra_named_child(node)?),
            "tuple_pattern" => {
                let mut cursor = node.walk();
                let comma = node.children(&mut cursor).any(|token| token.kind() == ",");
                if comma { None } else { self.name_of(sole_non_extra_named_child(node)?) }
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests;
