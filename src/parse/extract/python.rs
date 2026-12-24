// SPDX-License-Identifier: MIT AND BSD-2-Clause
//! This module extracts Python comments and Sphinx or Griffe docstrings.
//! It excludes PEP 723 metadata from the comments.

use std::collections::BTreeSet;
use std::sync::LazyLock;

use regex::Regex;
use tree_sitter::Node;

use super::treesitter::{comment_nodes, parse_tree, piece, piece_of_form};
use super::{CommentForm, DocstringKind, DocstringPrefix, DocstringQuote, DocstringSyntax, Piece};
use crate::parse::language::{Language, compiled_grammar_of};
use crate::text::position::ByteOffset;

static METADATA_START_REGEX: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"\A# /// [a-zA-Z0-9-]+\z"));

static METADATA_LINE_REGEX: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"\A#(?: .*)?\z"));

/// Returns the rows of the inline script metadata of PEP 723, from the line `# /// <type>` to the line `# ///`.
/// The metadata is TOML, so its comment lines contain no prose.
fn script_metadata_rows(lines: &[&str]) -> BTreeSet<usize> {
    let mut metadata_rows = BTreeSet::new();
    let mut start: Option<usize> = None;
    for (index, &line) in lines.iter().enumerate() {
        if let Some(begin) = start {
            if line == "# ///" {
                metadata_rows.extend(begin..=index);
                start = None;
            } else if !METADATA_LINE_REGEX.is_match(line) {
                start = None;
            }
        } else if METADATA_START_REGEX.is_match(line) {
            start = Some(index);
        }
    }
    metadata_rows
}

pub(super) fn sole_non_extra_named_child(node: Node<'_>) -> Option<Node<'_>> {
    let mut cursor = node.walk();
    let mut iter = node.named_children(&mut cursor).filter(|child| !child.is_extra());
    let first = iter.next()?;
    if iter.next().is_some() {
        return None;
    }
    Some(first)
}

/// Reports whether `node` is a string literal that Python reads as a string constant: it has no `b`, `f` or `t` prefix.
fn is_plain_string(node: Node<'_>, source_bytes: &[u8]) -> bool {
    if node.kind() != "string" {
        return false;
    }
    let mut cursor = node.walk();
    let Some(start) = node.named_children(&mut cursor).find(|c| c.kind() == "string_start") else {
        return false;
    };
    let bytes = &source_bytes[start.start_byte()..start.end_byte()];
    !bytes.iter().any(|b| matches!(b.to_ascii_lowercase(), b'b' | b'f' | b't'))
}

/// Reports whether `node` is a string or several consecutive strings that Python reads as one string constant.
/// `ast.get_docstring` accepts such a constant as a docstring.
/// One part with a `b`, `f` or `t` prefix disqualifies the constant.
pub(super) fn is_string_constant(node: Node<'_>, source_bytes: &[u8]) -> bool {
    if node.kind() != "concatenated_string" {
        return is_plain_string(node, source_bytes);
    }
    let mut cursor = node.walk();
    node.named_children(&mut cursor).filter(|child| !child.is_extra()).all(|part| is_plain_string(part, source_bytes))
}

/// Returns the string of `statement`, when the statement is an expression that contains one.
/// A string in parentheses, such as `("""text""")`, is the string inside them, as `ast.get_docstring` reads it.
pub(super) fn statement_string(statement: Node<'_>) -> Option<Node<'_>> {
    if statement.kind() != "expression_statement" {
        return None;
    }
    let mut node = sole_non_extra_named_child(statement)?;
    while node.kind() == "parenthesized_expression" {
        node = sole_non_extra_named_child(node)?;
    }
    matches!(node.kind(), "string" | "concatenated_string").then_some(node)
}

/// Returns the assignment of `statement`, which a string after it documents as an attribute.
/// A `type Alias = int` statement of PEP 695 counts too: `AssignmentLikeType` of `sphinx/pycode/parser.py` (Sphinx
/// 9.2.0) includes `ast.TypeAlias` beside `ast.Assign` and `ast.AnnAssign`.
pub(super) fn assignment_of(statement: Node<'_>) -> Option<Node<'_>> {
    if statement.kind() == "type_alias_statement" {
        return Some(statement);
    }
    if statement.kind() != "expression_statement" {
        return None;
    }
    let mut cursor = statement.walk();
    statement.named_children(&mut cursor).find(|child| !child.is_extra()).filter(|child| child.kind() == "assignment")
}

/// Returns the targets of `assignment`, in the order of `ast.Assign.targets`.
/// The tree nests a chain `a = b = 1` to the right, and the last value is the value of the assignment.
pub(super) fn assignment_targets(assignment: Node<'_>) -> Vec<Node<'_>> {
    let mut targets = Vec::new();
    let mut current = Some(assignment);
    while let Some(node) = current {
        targets.extend(node.child_by_field_name("left"));
        current = node.child_by_field_name("right").filter(|right| right.kind() == "assignment");
    }
    targets
}

/// Returns how many names the target `node` produces, or `None` where `get_lvar_names` raises `TypeError`.
/// This ports `get_lvar_names` of `sphinx/pycode/parser.py` (Sphinx 9.2.0, line 45).
/// `this` is the name of the first argument of the function that contains the assignment.
/// Outside a function it is none.
/// A subscript produces no variable.
/// A name produces one only where `this` is none or is that name.
/// An attribute produces one only where it is an attribute of `this`.
/// The members of a tuple or a list count when they produce one, and the function ignores the others.
fn variable_names(node: Node<'_>, source_bytes: &[u8], this: Option<&[u8]>) -> Option<usize> {
    let text = |node: Node<'_>| &source_bytes[node.byte_range()];
    match node.kind() {
        "identifier" => this.is_none_or(|name| name == text(node)).then_some(1),
        "attribute" => {
            let object = node.child_by_field_name("object").filter(|object| object.kind() == "identifier")?;
            this.is_some_and(|name| name == text(object)).then_some(1)
        }
        "pattern_list" | "tuple_pattern" | "list_pattern" => {
            let mut cursor = node.walk();
            Some(
                node.named_children(&mut cursor)
                    .filter(|child| !child.is_extra())
                    .filter_map(|child| variable_names(child, source_bytes, this))
                    .sum(),
            )
        }
        "list_splat_pattern" => {
            let mut cursor = node.walk();
            let inner = node.named_children(&mut cursor).find(|child| !child.is_extra())?;
            variable_names(inner, source_bytes, this)
        }
        _ => None,
    }
}

/// Returns the name of the first argument of the function `function`, which `get_self` treats as `self`.
fn first_argument<'s>(function: Node<'_>, source_bytes: &'s [u8]) -> Option<&'s [u8]> {
    let parameters = function.child_by_field_name("parameters")?;
    let mut cursor = parameters.walk();
    let first = parameters.named_children(&mut cursor).find(|child| !child.is_extra())?;
    let name = if first.kind() == "identifier" {
        first
    } else if matches!(first.kind(), "typed_parameter" | "default_parameter" | "typed_default_parameter") {
        let mut inner = first.walk();
        let name = first.named_children(&mut inner).find(|child| child.kind() == "identifier");
        name?
    } else {
        return None;
    };
    Some(&source_bytes[name.byte_range()])
}

/// This is where `VariableCommentPicker` records variables: `this` is the name that `get_self` returns there.
struct Recording<'s> {
    this: Option<&'s [u8]>,
}

/// Reports whether `try_statement` is a `try` with `except*`, which `ast` calls `TryStar`.
/// The grammar represents such a clause as an `except_clause` with a `*` token.
pub(super) fn has_except_group(try_statement: Option<Node<'_>>) -> bool {
    let Some(node) = try_statement else {
        return false;
    };
    let mut cursor = node.walk();
    node.named_children(&mut cursor).any(|clause| {
        let mut inner = clause.walk();
        clause.kind() == "except_clause" && clause.children(&mut inner).any(|token| token.kind() == "*")
    })
}

/// Returns where `VariableCommentPicker` of `sphinx/pycode/parser.py` records a variable for the node `node`, or none.
/// The picker visits the top level of a module and the body of a class.
/// It visits a function only when no function contains it, and it records the variables of `__init__` of a class only.
fn recording_context<'s>(node: Node<'_>, source_bytes: &'s [u8]) -> Option<Recording<'s>> {
    let mut scopes = Vec::new();
    let mut parent = node.parent();
    while let Some(ancestor) = parent {
        if matches!(ancestor.kind(), "function_definition" | "class_definition") {
            scopes.push(ancestor);
        }
        // `visit_Try` walks `body` and `orelse` only, so the picker never reaches a handler or `finally`.
        // A `try` with `except*` is `ast.TryStar`, which `generic_visit` walks whole.
        if matches!(ancestor.kind(), "except_clause" | "finally_clause") && !has_except_group(ancestor.parent()) {
            return None;
        }
        parent = ancestor.parent();
    }
    let Some(&nearest) = scopes.first() else {
        return Some(Recording { this: None });
    };
    if nearest.kind() == "class_definition" {
        return scopes.iter().all(|scope| scope.kind() == "class_definition").then_some(Recording { this: None });
    }
    let is_in_class = scopes.len() > 1 && scopes[1..].iter().all(|scope| scope.kind() == "class_definition");
    let is_init =
        nearest.child_by_field_name("name").is_some_and(|name| &source_bytes[name.byte_range()] == b"__init__");
    (is_in_class && is_init).then(|| Recording { this: first_argument(nearest, source_bytes) })
}

/// Reports whether the picker records a variable for `assignment`.
/// `targets[0]` decides for a string after the assignment, and every target decides for a comment (`all`).
/// `visit_Expr` reads `get_assign_targets(self.previous)[0]` only.
/// So a string after `a = b = 1` documents `a` and not `b`.
/// `_handle_assignment` collects the names of all the targets for a comment, so a `#:` comment documents both.
fn records_variable(assignment: Node<'_>, source_bytes: &[u8], all: bool) -> bool {
    let Some(Recording { this }) = recording_context(assignment, source_bytes) else {
        return false;
    };
    // `visit_TypeAlias` names the one variable `node.name.id`.
    // So the alias always produces a variable where the picker records one.
    if assignment.kind() == "type_alias_statement" {
        return true;
    }
    let targets = assignment_targets(assignment);
    let count = |target: Node<'_>| variable_names(target, source_bytes, this);
    if all {
        targets.iter().map(|&target| count(target)).sum::<Option<usize>>().is_some_and(|names| names > 0)
    } else {
        targets.first().and_then(|&target| count(target)).is_some_and(|names| names > 0)
    }
}

/// This enum represents what preceded a statement in a body, for the strings that document it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Before {
    /// The statement is the first of its body.
    Nothing,
    /// The previous statement is a docstring or an additional docstring.
    Docstring,
    /// The previous statement is an assignment that produces a variable.
    Assignment,
    Other,
}

/// Adds the docstrings of `statements`, the statements of one body, to `docstrings`.
/// When the first statement is a string, it is the docstring.
/// A string right after a docstring is an additional docstring.
/// A string right after an assignment is an attribute docstring where `VariableCommentPicker.visit_Expr` of
/// `sphinx/pycode/parser.py` records a variable.
/// That is the top level of a module or a class, and the blocks of the compound statements there.
/// The picker records a variable in `__init__` of a class too, for an assignment to an attribute of the first argument.
/// PEP 257 names the three places without the compound statements, which the picker adds.
/// Consecutive strings form one string constant, and it occupies the place of a docstring as one string does.
/// The scan records with each string whether it follows an assignment.
/// A string after an assignment is the docstring of a variable.
/// The picker enters `if`, `for`, `while`, `with`, `try` and `match` too, so `scan_compound` reads their bodies.
fn scan_body<'t>(statements: &[Node<'t>], source_bytes: &[u8], docstrings: &mut Vec<(Node<'t>, DocstringKind)>) {
    scan_statements(statements, Before::Nothing, true, source_bytes, docstrings);
}

/// Scans `statements`, the statements of one block after `before`, and returns what precedes the next statement.
/// `top` is true for the body of a module, a class or a function.
/// A docstring and an additional docstring can appear there.
/// A block of a compound statement has neither, so only a string right after an assignment counts there.
fn scan_statements<'t>(
    statements: &[Node<'t>],
    mut before: Before,
    top: bool,
    source_bytes: &[u8],
    docstrings: &mut Vec<(Node<'t>, DocstringKind)>,
) -> Before {
    // A `#` comment is not a node of `ast`, so it appears between the assignment and its string without ending it.
    // The grammar produces comments as extra nodes, and the callers drop them.
    for &statement in statements {
        before = match statement_string(statement) {
            Some(string) if is_string_constant(string, source_bytes) => {
                let reads = if top {
                    matches!(before, Before::Nothing | Before::Docstring | Before::Assignment)
                } else {
                    before == Before::Assignment
                };
                if reads {
                    docstrings.push((
                        string,
                        if before == Before::Assignment { DocstringKind::Assigned } else { DocstringKind::Item },
                    ));
                    if top { Before::Docstring } else { Before::Other }
                } else {
                    Before::Other
                }
            }
            None => match assignment_of(statement) {
                Some(assignment) if records_variable(assignment, source_bytes, false) => Before::Assignment,
                Some(_) => Before::Other,
                None => {
                    scan_compound(statement, before, source_bytes, docstrings);
                    Before::Other
                }
            },
            Some(_) => Before::Other,
        };
    }
    before
}

/// Returns the statements of the block of the clause `clause`: its `body` or `consequence`, or its only block.
pub(super) fn clause_statements(clause: Node<'_>) -> Vec<Node<'_>> {
    let mut cursor = clause.walk();
    let block = clause
        .child_by_field_name("body")
        .or_else(|| clause.child_by_field_name("consequence"))
        .or_else(|| clause.named_children(&mut cursor).find(|child| child.kind() == "block"));
    let Some(block) = block else {
        return Vec::new();
    };
    let mut cursor = block.walk();
    block.named_children(&mut cursor).filter(|child| !child.is_extra()).collect()
}

/// Scans the blocks of `statement`, a compound statement, for the docstrings of variables, as the picker walks them.
/// `before` is what appears before the statement.
///
/// `VariableCommentPicker.visit` (`sphinx/pycode/parser.py`, Sphinx 9.2.0) sets `self.previous` to each node that it
/// leaves.
/// `visit_Expr` accepts a string for the docstring of a variable only when `previous` is an assignment.
/// So what a block starts with follows from the order in which the picker leaves nodes.
/// - The block of `if`, `for`, `while`, `with` and `match` follows the test, the target or the pattern.
///   `generic_visit` leaves that first, so no assignment precedes the block.
/// - An `else` block follows the last statement of the block before it.
///   So a string there can document an assignment that ends that block.
/// - `visit_Try` visits `body` and `orelse` only, with no node of its own in front of them.
///   So the first statement of the `try` block follows the statement before the `try`.
///   The handlers and `finally` are not part of what it visits, as its docstring says.
///   A `try` with `except*` is `ast.TryStar`, which has no `visit_TryStar`.
///   `generic_visit` walks every clause of it.
/// - A compound statement is itself the node that the picker leaves last.
///   So nothing documents an assignment after it.
fn scan_compound<'t>(
    statement: Node<'t>,
    before: Before,
    source_bytes: &[u8],
    docstrings: &mut Vec<(Node<'t>, DocstringKind)>,
) {
    let mut scan = |clause: Node<'t>, initial: Before| {
        scan_statements(&clause_statements(clause), initial, false, source_bytes, docstrings)
    };
    let mut cursor = statement.walk();
    let children: Vec<Node<'t>> = statement.named_children(&mut cursor).filter(|child| !child.is_extra()).collect();
    match statement.kind() {
        "if_statement" => {
            let mut end = scan(statement, Before::Other);
            for clause in children.iter().filter(|child| matches!(child.kind(), "elif_clause" | "else_clause")) {
                end = scan(*clause, if clause.kind() == "else_clause" { end } else { Before::Other });
            }
        }
        "for_statement" | "while_statement" => {
            let mut end = scan(statement, Before::Other);
            for clause in children.iter().filter(|child| child.kind() == "else_clause") {
                end = scan(*clause, end);
            }
        }
        "with_statement" => {
            scan(statement, Before::Other);
        }
        "match_statement" => {
            let Some(block) = statement.child_by_field_name("body") else {
                return;
            };
            let mut cursor = block.walk();
            let cases: Vec<Node<'t>> =
                block.named_children(&mut cursor).filter(|c| c.kind() == "case_clause").collect();
            for case in cases {
                scan(case, Before::Other);
            }
        }
        "try_statement" => {
            let star = has_except_group(Some(statement));
            let first = if before == Before::Assignment { Before::Assignment } else { Before::Other };
            let mut end = scan(statement, first);
            if star {
                for clause in children.iter().filter(|child| child.kind() == "except_clause") {
                    scan(*clause, Before::Other);
                }
                end = Before::Other;
            }
            for clause in children.iter().filter(|child| child.kind() == "else_clause") {
                end = scan(*clause, end);
            }
            if star {
                for clause in children.iter().filter(|child| child.kind() == "finally_clause") {
                    scan(*clause, end);
                }
            }
        }
        _ => {}
    }
}

/// Reports whether the function `function` is a property of a class.
/// napoleon treats the docstring of a property as the docstring of a variable.
///
/// `_parse` of `sphinx/ext/napoleon/docstring.py` (Sphinx 9.2.0) does so when `what` is `attribute`, `data` or
/// `property`.
/// Then the text before the first colon is a type.
/// autodoc passes `property` for a member of a class that `PropertyDocumenter.can_document_member` accepts.
/// That is an object for which `sphinx.util.inspect.isproperty` is true (`property` and `functools.cached_property`).
/// It is also a `classmethod` that wraps one.
/// The reader imports no module, so it cannot inspect the object and uses the name of the decorator instead.
/// The names are `property`, `cached_property`, `abstractproperty` and `getter`.
/// Each name can occur alone or as the last part of a dotted name.
/// Examples are `functools.cached_property`, `abc.abstractproperty` and `value.getter`.
/// A `setter` or a `deleter` defines a property too, but its docstring is not part of the property.
/// `property.setter` retains the documentation of the getter.
/// A name matches only the decorator that the source writes, so it misses three cases.
/// The first is an alias (`prop = property`).
/// The second is a subclass of `property` under another name.
/// The third is a decorator that returns a property, such as one of a library.
/// Such a function is a plain function for the reader, and the text before the first colon of its docstring stays
/// prose.
fn is_property(function: Node<'_>, source_bytes: &[u8]) -> bool {
    let Some(decorated) = function.parent().filter(|parent| parent.kind() == "decorated_definition") else {
        return false;
    };
    // `ClassLevelDocumenter` documents only the members of a class.
    // So a decorated function outside a class is not a property.
    let is_in_class =
        decorated.parent().and_then(|block| block.parent()).is_some_and(|owner| owner.kind() == "class_definition");
    if !is_in_class {
        return false;
    }
    let mut cursor = decorated.walk();
    decorated.named_children(&mut cursor).filter(|child| child.kind() == "decorator").any(|decorator| {
        let mut inner = decorator.walk();
        let Some(expression) = decorator.named_children(&mut inner).find(|child| !child.is_extra()) else {
            return false;
        };
        let name = match expression.kind() {
            "identifier" => Some(expression),
            "attribute" => expression.child_by_field_name("attribute"),
            _ => None,
        };
        name.is_some_and(|name| {
            matches!(
                &source_bytes[name.byte_range()],
                b"property" | b"cached_property" | b"abstractproperty" | b"getter"
            )
        })
    })
}

/// Returns each docstring of a Python tree as its string node.
/// A docstring is the first statement of a module, a class or a function.
/// It is a plain string, or several plain strings in a row.
/// The function returns the additional docstrings and the attribute docstrings of PEP 257 as well.
/// For each one, it returns what the docstring documents, such as a variable for a string after an assignment.
pub(super) fn docstrings<'t>(root: Node<'t>, source_bytes: &[u8]) -> Vec<(Node<'t>, DocstringKind)> {
    let mut docstrings = Vec::new();
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        let body = match node.kind() {
            "module" => Some(node),
            "class_definition" | "function_definition" => node.child_by_field_name("body"),
            _ => None,
        };
        if let Some(body) = body {
            let mut cursor = body.walk();
            let statements: Vec<Node<'_>> =
                body.named_children(&mut cursor).filter(|child| !child.is_extra()).collect();
            let first = docstrings.len();
            scan_body(&statements, source_bytes, &mut docstrings);
            // The docstring of a property is the first statement, which is the first string that the scan found.
            if node.kind() == "function_definition"
                && is_property(node, source_bytes)
                && let (Some(entry), Some(statement)) = (docstrings.get_mut(first), statements.first())
                && statement_string(*statement).is_some_and(|string| string.id() == entry.0.id())
            {
                entry.1 = DocstringKind::Property;
            }
        }
        let mut cursor = node.walk();
        let children: Vec<Node<'_>> = node.named_children(&mut cursor).filter(|child| !child.is_extra()).collect();
        for child in children.into_iter().rev() {
            stack.push(child);
        }
    }
    docstrings
}

/// Returns the rows where a `#:` comment documents an assignment.
/// A run of `#:` lines on their own lines documents the assignment on the next line.
/// The assignment must appear first on its line, as `_collect_doc_comment` of `sphinx/pycode/parser.py` checks.
/// A `#:` comment after code documents the assignment that ends right before it.
/// `AfterCommentParser` accepts the comment that follows the right-hand value.
/// A `;` or another statement ends the value before the comment.
/// Only an assignment for which the picker records a variable counts.
/// `_collect_doc_comment` (Sphinx 9.2.0) walks up from the assignment while a line matches `comment_re`.
/// So a line that is not a `#:` comment ends the run, and only the `#:` lines that touch the assignment document it.
/// It looks for a `#:` comment after the code first and returns when it finds one.
/// So the lines before such an assignment document nothing.
fn doc_comment_rows(
    root: Node<'_>,
    source_bytes: &[u8],
    nodes: &[Node<'_>],
    follows_code_by_node: &[bool],
) -> BTreeSet<usize> {
    let (mut starts, mut ends) = (BTreeSet::new(), Vec::new());
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        if let Some(assignment) = assignment_of(node)
            && records_variable(assignment, source_bytes, true)
        {
            let line_start = source_bytes[..node.start_byte()].iter().rposition(|&b| b == b'\n').map_or(0, |at| at + 1);
            if source_bytes[line_start..node.start_byte()].iter().all(|&b| matches!(b, b' ' | b'\t' | 0x0c)) {
                starts.insert(node.start_position().row);
            }
            ends.push((node.end_position().row, node.end_byte(), node.start_position().row));
        }
        let mut cursor = node.walk();
        stack.extend(node.named_children(&mut cursor));
    }
    let mut documenting_rows = BTreeSet::new();
    let mut run: Vec<usize> = Vec::new();
    // This set contains the rows of the assignments that a `#:` comment after their code documents.
    let after_rows: BTreeSet<usize> = nodes
        .iter()
        .zip(follows_code_by_node)
        .filter(|&(node, &code)| code && source_bytes[node.start_byte()..].starts_with(b"#:"))
        .flat_map(|(node, _)| {
            let (row, start) = (node.start_position().row, node.start_byte());
            ends.iter()
                .filter(move |&&(end_row, end_byte, _)| {
                    end_row == row && source_bytes[end_byte..start].iter().all(|&b| matches!(b, b' ' | b'\t' | 0x0c))
                })
                .map(|&(_, _, start_row)| start_row)
        })
        .collect();
    let flush = |run: &mut Vec<usize>, documenting_rows: &mut BTreeSet<usize>| {
        if let Some(&last) = run.last()
            && starts.contains(&(last + 1))
            && !after_rows.contains(&(last + 1))
        {
            documenting_rows.extend(run.iter().copied());
        }
        run.clear();
    };
    let mut comments: Vec<(usize, bool, usize)> = nodes
        .iter()
        .zip(follows_code_by_node)
        .map(|(node, &code)| (node.start_position().row, code, node.start_byte()))
        .collect();
    comments.sort_unstable();
    for (row, code, start) in comments {
        if code {
            flush(&mut run, &mut documenting_rows);
            let follows = |&(end_row, end_byte, _): &(usize, usize, usize)| {
                end_row == row && source_bytes[end_byte..start].iter().all(|&b| matches!(b, b' ' | b'\t' | 0x0c))
            };
            if ends.iter().any(follows) {
                documenting_rows.insert(row);
            }
        } else if source_bytes[start..].starts_with(b"#:") {
            if run.last().is_some_and(|&last| last + 1 != row) {
                flush(&mut run, &mut documenting_rows);
            }
            run.push(row);
        } else {
            // A plain comment line is not a line of the run, and the lines above it no longer touch the assignment.
            flush(&mut run, &mut documenting_rows);
        }
    }
    flush(&mut run, &mut documenting_rows);
    documenting_rows
}

/// Returns the comments and the docstrings of a Python source.
/// With `uses_griffe`, the docstrings are those that Griffe extracts, and no `#:` comment documents a variable.
/// It returns `None` when the grammar of tree-sitter does not accept the syntax of the source.
pub(super) fn pieces(text: &str, uses_griffe: bool) -> Option<Vec<Piece<'_>>> {
    let source_bytes = text.as_bytes();
    let compiled_grammar = compiled_grammar_of(Language::Python);
    let tree = parse_tree(Language::Python, &compiled_grammar.language, source_bytes)?;
    let root = tree.root_node();
    // The recovery of the parser from a syntax error can misplace a string or a comment.
    // So the function returns `None` for a file with such an error.
    // The grammar rejects some valid syntax too, such as `def f[T = int](x: T)` of Python 3.13.
    // From a file that Python rejects, Python and Sphinx read no docstring either: `ast.parse` raises, and
    // `ModuleAnalyzer` fails.
    if root.has_error() {
        return None;
    }
    let lines: Vec<&str> = text.lines().collect();
    let metadata = script_metadata_rows(&lines);
    let found_docstrings =
        if uses_griffe { super::griffe::docstrings(root, source_bytes) } else { docstrings(root, source_bytes) };
    // A comment between the parts of a docstring is not a comment of the file: Python drops it, and so does the value.
    let mut nodes = comment_nodes(root, Language::Python, compiled_grammar.query.as_ref(), source_bytes);
    nodes.retain(|node| {
        !found_docstrings
            .iter()
            .any(|(string, _)| string.start_byte() <= node.start_byte() && node.end_byte() <= string.end_byte())
    });
    let mut pieces: Vec<Piece<'_>> = nodes
        .iter()
        .filter(|node| !metadata.contains(&node.start_position().row))
        .filter_map(|&node| piece(Language::Python, text, node, &nodes, ByteOffset::ZERO))
        .collect();
    // `pieces` lacks the comments of the script metadata, so the flags are computed from `nodes`.
    // `doc_comment_rows` pairs `nodes` with these flags.
    let follows_code_by_node: Vec<bool> = nodes
        .iter()
        .map(|&node| {
            piece(Language::Python, text, node, &nodes, ByteOffset::ZERO).is_some_and(|item| item.follows_code)
        })
        .collect();
    let documenting_rows =
        if uses_griffe { BTreeSet::new() } else { doc_comment_rows(root, source_bytes, &nodes, &follows_code_by_node) };
    for piece in &mut pieces {
        piece.is_doc_by_position = piece.text.starts_with("#:") && documenting_rows.contains(&piece.line.index());
    }
    for (node, kind) in found_docstrings {
        let form = CommentForm::Docstring(parse_docstring_syntax(&text[node.byte_range()], kind));
        pieces.push(piece_of_form(form, text, node, &nodes, ByteOffset::ZERO));
    }
    Some(pieces)
}

/// Parses the prefix and quotation marks at the start of a Python plain string docstring `text`.
fn parse_docstring_syntax(text: &str, kind: DocstringKind) -> DocstringSyntax {
    let prefix_len = text.bytes().take_while(u8::is_ascii_alphabetic).count();
    let prefix = match &text[..prefix_len] {
        "r" => DocstringPrefix::LowerR,
        "R" => DocstringPrefix::UpperR,
        "u" => DocstringPrefix::LowerU,
        "U" => DocstringPrefix::UpperU,
        _ => DocstringPrefix::None,
    };
    let rest = &text[prefix_len..];
    let quote = if rest.starts_with("\"\"\"") {
        DocstringQuote::TripleDouble
    } else if rest.starts_with("'''") {
        DocstringQuote::TripleSingle
    } else if rest.starts_with('\'') {
        DocstringQuote::Single
    } else {
        DocstringQuote::Double
    };
    DocstringSyntax { kind, prefix, quote }
}
