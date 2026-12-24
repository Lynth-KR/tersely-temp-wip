// SPDX-License-Identifier: MIT
//! This module extracts and classifies Ruby comments according to YARD 0.9.47.
//!
//! It ports comment collection and statement attachment from `lib/yard/parser/ruby/ruby_parser.rb`.
//! It also ports magic-comment filtering (`source_parser.rb`) and target predicates (`handlers/ruby/`).

use std::collections::{BTreeMap, HashMap};
use std::ops::Range;
use std::sync::LazyLock;

use regex::Regex;
use tree_sitter::Node;

use super::Piece;
use super::treesitter::{comment_nodes, parse_tree, piece};
use crate::parse::language::{Language, compiled_grammar_of};
use crate::text::position::ByteOffset;

/// This pattern matches `SourceParser::SHEBANG_LINE` in `lib/yard/parser/source_parser.rb`.
/// Its `\S` is a character that is not ASCII whitespace, as `\S` of Ruby is.
static SHEBANG_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::compile_regex(r"\A[ \t\r\n\x0B\x0C]*#![^ \t\r\n\x0B\x0C]+"));

/// This pattern matches `SourceParser::ENCODING_LINE` for `#` comments in `lib/yard/parser/source_parser.rb`.
static ENCODING_RE: LazyLock<Regex> = LazyLock::new(|| {
    crate::compile_regex(r"(?i)\A[ \t\r\n\x0B\x0C]*#+.*coding[ \t\r\n\x0B\x0C]*[:=]{1,2}[ \t\r\n\x0B\x0C]*[a-z0-9_\-]+")
});

/// This pattern matches `SourceParser::FROZEN_STRING_LINE` in `lib/yard/parser/source_parser.rb`.
static FROZEN_STRING_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::compile_regex(r"(?i)frozen[-_]string[-_]literal:[ \t\r\n\x0B\x0C]+(?:true|false)"));

/// This pattern matches a disconnecting `#-` line in `add_comment` of `lib/yard/parser/ruby/ruby_parser.rb`.
static DISCONNECT_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::compile_regex(r"\A[ \t\r\n\x0B\x0C]*#-[ \t\r\n\x0B\x0C]*\z"));

/// This pattern matches `DocstringParser::META_MATCH` in `lib/yard/docstring_parser.rb`.
static META_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::compile_regex(r"(?i)\A@(!)?((?:[A-Za-z0-9_]\.?)+)(?:[ \t\r\n\x0B\x0C]+(.*))?\z"));

/// This pattern matches `DSLHandlerMethods#implicit_docstring?` in `lib/yard/handlers/ruby/dsl_handler_methods.rb`.
/// Its `\b` is the ASCII word boundary.
static IMPLICIT_TAG_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::compile_regex(r"\A@!?(?:method|attribute|overload|visibility|scope|return)(?-u:\b)"));

/// This pattern matches `CodeObjects::METHODNAMEMATCH` in `lib/yard/code_objects/base.rb` (ASCII `\w` as in Ruby).
static METHOD_NAME_RE: LazyLock<Regex> = LazyLock::new(|| {
    crate::compile_regex(
        r"\A(?:[a-zA-Z_](?-u:\w)*[!?=]?|[-+~]@|<<|>>|=~|===?|![=~]?|<=>|[<>]=?|\*\*|[-/+%^&*~`|]|\[\]=?)\z",
    )
});

/// This list matches `DSLHandlerMethods::IGNORE_METHODS` in `lib/yard/handlers/ruby/dsl_handler_methods.rb`.
const IGNORE_METHODS: &[&str] = &[
    "alias",
    "alias_method",
    "autoload",
    "attr",
    "attr_accessor",
    "attr_reader",
    "attr_writer",
    "extend",
    "include",
    "module_function",
    "public",
    "private",
    "protected",
    "private_constant",
    "private_class_method",
    "public_class_method",
];

const DECORATOR_METHODS: &[&str] =
    &["private", "protected", "public", "module_function", "private_class_method", "public_class_method"];

const ATTRIBUTE_METHODS: &[&str] = &["attr", "attr_reader", "attr_writer", "attr_accessor"];

const LEGACY_DIRECTIVES: &[&str] = &["attribute", "endgroup", "group", "macro", "method", "scope", "visibility"];

fn is_ruby_ws(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\r' | b'\n' | 0x0b | 0x0c)
}

fn is_ruby_ws_char(ch: char) -> bool {
    matches!(ch, ' ' | '\t' | '\r' | '\n' | '\x0B' | '\x0C')
}

/// Drops leading shebang, encoding, and `frozen_string_literal` comments as `on_comment` in
/// `lib/yard/parser/ruby/ruby_parser.rb` does while `@last_ns_token` is empty.
fn filter_magic_comments<'t>(text: &str, nodes: Vec<Node<'t>>) -> Vec<Node<'t>> {
    let bytes = text.as_bytes();
    let mut retained = Vec::with_capacity(nodes.len());
    let mut byte_pos = 0usize;
    let mut seen_encoding = false;
    let mut stopped = false;

    for node in nodes {
        if !stopped {
            if bytes[byte_pos..node.start_byte()].iter().all(|&b| is_ruby_ws(b)) {
                let raw = text[node.start_byte()..node.end_byte()].trim_end_matches(['\r', '\n']);
                if raw.starts_with('#') {
                    if !seen_encoding && SHEBANG_RE.is_match(raw) {
                        byte_pos = node.end_byte();
                        continue;
                    }
                    if ENCODING_RE.is_match(raw) {
                        seen_encoding = true;
                        byte_pos = node.end_byte();
                        continue;
                    }
                    if FROZEN_STRING_RE.is_match(raw) {
                        byte_pos = node.end_byte();
                        continue;
                    }
                }
                stopped = true;
            } else {
                stopped = true;
            }
        }
        retained.push(node);
    }
    retained
}

/// Strips leading `#` runs and at most one ASCII whitespace character as `on_comment` in
/// `lib/yard/parser/ruby/ruby_parser.rb` (`gsub(/^(\#+)\s{0,1}/, '').chomp`) does.
fn strip_hash_line(line: &str) -> &str {
    let trimmed = line.trim_end_matches(['\r', '\n']);
    let after_hashes = trimmed.trim_start_matches('#');
    if after_hashes.len() < trimmed.len() {
        after_hashes.strip_prefix(is_ruby_ws_char).unwrap_or(after_hashes)
    } else {
        trimmed
    }
}

/// Extracts the interior lines of an embedded `=begin`..`=end` comment as `on_embdoc_beg`/`on_embdoc`/`on_embdoc_end`
/// in `lib/yard/parser/ruby/ruby_parser.rb` do.
fn embdoc_body(raw: &str) -> String {
    let Some(after_beg) = raw.find('\n').map(|pos| pos + 1) else {
        return String::new();
    };
    let rest = &raw[after_beg..];
    if let Some(last_nl) = rest.rfind('\n') {
        let last_line = &rest[last_nl + 1..];
        if last_line.starts_with("=end") {
            return rest[..=last_nl].to_string();
        }
    } else if rest.starts_with("=end") {
        return String::new();
    }
    rest.to_string()
}

struct Candidate {
    pieces: Range<usize>,
    last_line: usize,
    hash_flag: bool,
    disconnected: bool,
    comment_text: String,
    doc: bool,
}

/// Groups consecutive same-column `#` lines and standalone `=begin` blocks as `on_comment` and `on_embdoc_*` in
/// `lib/yard/parser/ruby/ruby_parser.rb` do.
fn build_candidates(pieces: &[Piece<'_>]) -> Vec<Candidate> {
    let mut candidates: Vec<Candidate> = Vec::new();
    let mut idx = 0usize;
    while idx < pieces.len() {
        let first = &pieces[idx];
        let is_block = first.form.is_block();
        let mut end = idx + 1;
        // A comment after code includes the lines under it at its column too, as YARD 0.9.47 groups them.
        if !is_block {
            let mut prev_line = first.last_line();
            let col = first.start;
            while end < pieces.len() {
                let next = &pieces[end];
                if next.form.is_block() || next.follows_code || next.start != col || next.line != prev_line.next() {
                    break;
                }
                prev_line = next.last_line();
                end += 1;
            }
        }

        let last = &pieces[end - 1];
        let last_line = last.last_line().get();
        let hash_flag = !is_block && first.text.bytes().take_while(|&b| b == b'#').count() == 2;
        let disconnected = !is_block && DISCONNECT_RE.is_match(last.text);
        let comment_text = if is_block {
            embdoc_body(first.text)
        } else {
            pieces[idx..end].iter().map(|p| strip_hash_line(p.text)).collect::<Vec<_>>().join("\n")
        };

        candidates.push(Candidate { pieces: idx..end, last_line, hash_flag, disconnected, comment_text, doc: false });
        idx = end;
    }
    candidates
}

/// Reports whether `comment_text` parses a YARD directive according to `parse_content` and `tag_is_directive?` in
/// `lib/yard/docstring_parser.rb`.
fn has_directive(comment_text: &str) -> bool {
    comment_text.split('\n').any(|line| {
        let line = line.strip_suffix('\r').unwrap_or(line);
        let Some(caps) = META_RE.captures(line) else {
            return false;
        };
        caps.get(1).is_some() || caps.get(2).is_some_and(|m| LEGACY_DIRECTIVES.contains(&m.as_str()))
    })
}

/// Reports whether `comment_text` contains an implicit DSL documentation tag according to
/// `DSLHandlerMethods#implicit_docstring?` in `lib/yard/handlers/ruby/dsl_handler_methods.rb`.
fn has_implicit_tag(comment_text: &str) -> bool {
    comment_text.split('\n').any(|line| IMPLICIT_TAG_RE.is_match(line.strip_suffix('\r').unwrap_or(line)))
}

/// Reports whether `comment_text` has a `@!macro [attach]` tag (`MacroDirective#attach?` in
/// `lib/yard/tags/directives.rb`).
fn has_attach_macro_tag(comment_text: &str) -> bool {
    for line in comment_text.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)) {
        let Some(caps) = META_RE.captures(line) else { continue };
        if caps.get(2).is_none_or(|m| m.as_str() != "macro") {
            continue;
        }
        let rest = caps.get(3).map_or("", |m| m.as_str()).trim_start();
        if rest.starts_with('[')
            && let Some(close) = rest.find(']')
            && rest[..close].contains("attach")
        {
            return true;
        }
    }
    false
}

/// Reports whether the data of the `@!macro` in `comment_text` contains a directive, as `txt.match(/^\s*@!/)` of
/// `DSLHandlerMethods#handle_comments` tests the expanded data.
/// The data is the indented lines after the line of the tag.
fn expands_to_directive(comment_text: &str) -> bool {
    let lines: Vec<&str> = comment_text.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)).collect();
    let Some(at) = lines
        .iter()
        .position(|line| META_RE.captures(line).is_some_and(|caps| caps.get(2).is_some_and(|m| m.as_str() == "macro")))
    else {
        return false;
    };
    lines[at + 1..]
        .iter()
        .take_while(|line| line.trim().is_empty() || line.starts_with([' ', '\t']))
        .any(|line| line.trim_start().starts_with("@!"))
}

/// Reports whether `comment_text` defines a macro that YARD attaches to a class method, such as `def self.foo`.
/// `MacroDirective#attach?` of `lib/yard/tags/directives.rb` requires `[new]`, `[attach]` or an indented body.
fn defines_new_macro(comment_text: &str) -> bool {
    let lines: Vec<&str> = comment_text.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)).collect();
    for (i, line) in lines.iter().enumerate() {
        let Some(caps) = META_RE.captures(line) else { continue };
        let name = caps.get(2).map_or("", |m| m.as_str());
        if name != "macro" {
            continue;
        }
        let rest = caps.get(3).map_or("", |m| m.as_str());
        if rest.trim_start().starts_with('[')
            && let Some(close) = rest.find(']')
            && (rest[..close].contains("new") || rest[..close].contains("attach"))
        {
            return true;
        }
        if lines.get(i + 1).is_some_and(|next| !next.trim().is_empty() && next.starts_with([' ', '\t'])) {
            return true;
        }
    }
    false
}

/// This is one step of the walk over the statements of a source, which `Walker::run` pops from its stack.
enum Task<'t> {
    List {
        node: Node<'t>,
        in_namespace: bool,
        process_handlers: bool,
    },
    CompoundClause {
        node: Node<'t>,
        in_namespace: bool,
        process_handlers: bool,
    },
    Statement {
        node: Node<'t>,
        in_namespace: bool,
        process_handlers: bool,
    },
    Recurse {
        node: Node<'t>,
        in_namespace: bool,
        process_handlers: bool,
    },
    Block {
        node: Node<'t>,
        in_namespace: bool,
        process_handlers: bool,
    },
    Inner {
        node: Node<'t>,
        in_namespace: bool,
    },
    DecoratorArgs {
        call: Node<'t>,
    },
    Flush {
        before_line: usize,
        in_namespace: bool,
    },
    /// The walk leaves the body of a class, a module or a method.
    Leave,
}

/// Tracks candidate attachment across statements, simulating `insert_comments` and `add_comment` in
/// `lib/yard/parser/ruby/ruby_parser.rb` and handler registration in `lib/yard/handlers/ruby/`.
struct Walker<'a> {
    src: &'a str,
    candidates: Vec<Candidate>,
    by_line: BTreeMap<usize, usize>,
    /// This maps the name of each method with an attached macro from earlier in this file.
    /// The value indicates whether the data of its macro contains a directive.
    /// Macros defined in other files are out of reach because extraction reads one file at a time.
    attached_macros: HashMap<String, bool>,
    /// This contains, for each class, module or method whose body the walk is in, whether it is a singleton class.
    /// An example of a singleton class is `class << self`.
    scopes: Vec<bool>,
}

impl<'a> Walker<'a> {
    fn new(src: &'a str, candidates: Vec<Candidate>) -> Self {
        let mut by_line = BTreeMap::new();
        for (idx, cand) in candidates.iter().enumerate() {
            by_line.insert(cand.last_line, idx);
        }
        Self { src, candidates, by_line, attached_macros: HashMap::new(), scopes: Vec::new() }
    }

    fn text(&self, node: Node<'_>) -> &'a str {
        &self.src[node.byte_range()]
    }

    /// Simulates `insert_comments` (`ruby_parser.rb:694-706`) for one statement `stmt`.
    fn attach_for(&mut self, stmt: Node<'_>) -> Option<usize> {
        let n_l = stmt.start_position().row + 1;
        let mut attached = None;
        for line in [n_l.saturating_sub(1), n_l.saturating_sub(2), n_l] {
            if line == 0 {
                continue;
            }
            if let Some(&idx) = self.by_line.get(&line)
                && !self.candidates[idx].comment_text.is_empty()
            {
                // `add_comment` (`ruby_parser.rb:761`) returns early for `#-` without deleting `@comments[line]`.
                // `insert_comments` (`ruby_parser.rb:699`) still breaks out of the line search.
                if !self.candidates[idx].disconnected {
                    self.by_line.remove(&line);
                    attached = Some(idx);
                }
                break;
            }
        }
        attached
    }

    /// Consumes standalone comments whose last line precedes `before_line` (`ruby_parser.rb:704-706`, `735-750`).
    fn flush_standalone(&mut self, before_line: usize, in_namespace: bool) {
        let keys: Vec<usize> = self.by_line.range(..before_line).map(|(&k, _)| k).collect();
        for line in keys {
            if let Some(idx) = self.by_line.get(&line).copied() {
                if self.candidates[idx].disconnected {
                    continue;
                }
                self.by_line.remove(&line);
                if in_namespace && has_directive(&self.candidates[idx].comment_text) {
                    self.candidates[idx].doc = true;
                }
            }
        }
    }

    /// Runs `first` and every task that it adds, in the order of a recursive walk.
    /// The walk maintains its own stack of tasks, because a source can nest statements as deep as its text extends.
    fn run(&mut self, first: Task<'_>) {
        let mut stack = vec![first];
        while let Some(task) = stack.pop() {
            match task {
                Task::List { node, in_namespace, process_handlers } => {
                    Self::visit_list(node, in_namespace, process_handlers, &mut stack);
                }
                Task::CompoundClause { node, in_namespace, process_handlers } => {
                    Self::visit_compound_clause(node, in_namespace, process_handlers, &mut stack);
                }
                Task::Statement { node, in_namespace, process_handlers } => {
                    self.visit_statement(node, in_namespace, process_handlers, &mut stack);
                }
                Task::Recurse { node, in_namespace, process_handlers } => {
                    self.recurse_statement(node, in_namespace, process_handlers, &mut stack);
                }
                Task::Block { node, in_namespace, process_handlers } => {
                    Self::visit_block_node(node, in_namespace, process_handlers, &mut stack);
                }
                Task::Inner { node, in_namespace } => Self::consume_inner_statements(node, in_namespace, &mut stack),
                Task::DecoratorArgs { call } => self.recurse_decorator_args(call, &mut stack),
                Task::Flush { before_line, in_namespace } => self.flush_standalone(before_line, in_namespace),
                Task::Leave => {
                    self.scopes.pop();
                }
            }
        }
    }

    /// Adds `tasks` to `stack` so that the first of them runs first.
    fn push_in_order<'t>(stack: &mut Vec<Task<'t>>, tasks: Vec<Task<'t>>) {
        stack.extend(tasks.into_iter().rev());
    }

    /// Visits a statement list (`program`, `body_statement`, `block_body`, `then`, `else`, `ensure`).
    fn visit_list<'t>(container: Node<'t>, in_namespace: bool, process_handlers: bool, stack: &mut Vec<Task<'t>>) {
        let mut cursor = container.walk();
        let mut tasks = Vec::new();
        for child in container.named_children(&mut cursor) {
            if child.is_extra() {
                continue;
            }
            tasks.push(if matches!(child.kind(), "rescue" | "else" | "ensure") {
                Task::CompoundClause { node: child, in_namespace, process_handlers }
            } else {
                Task::Statement { node: child, in_namespace, process_handlers }
            });
        }
        Self::push_in_order(stack, tasks);
    }

    fn visit_compound_clause<'t>(
        node: Node<'t>,
        in_namespace: bool,
        process_handlers: bool,
        stack: &mut Vec<Task<'t>>,
    ) {
        let mut cursor = node.walk();
        let mut tasks = Vec::new();
        for child in node.named_children(&mut cursor) {
            if child.is_extra() {
                continue;
            }
            match child.kind() {
                "then" | "else" | "ensure" => tasks.push(Task::List { node: child, in_namespace, process_handlers }),
                "exceptions" | "exception_variable" => {}
                _ => tasks.push(Task::Statement { node: child, in_namespace, process_handlers }),
            }
        }
        Self::push_in_order(stack, tasks);
    }

    fn visit_statement<'t>(
        &mut self,
        raw_stmt: Node<'t>,
        in_namespace: bool,
        process_handlers: bool,
        stack: &mut Vec<Task<'t>>,
    ) {
        let stmt = if matches!(raw_stmt.kind(), "if_modifier" | "unless_modifier") {
            raw_stmt.child_by_field_name("body").unwrap_or(raw_stmt)
        } else {
            raw_stmt
        };

        let attached = self.attach_for(stmt);
        let stmt_line = stmt.start_position().row + 1;
        self.flush_standalone(stmt_line, in_namespace && process_handlers);

        if let Some(idx) = attached
            && process_handlers
            && self.is_doc_target(stmt, idx, in_namespace)
        {
            self.candidates[idx].doc = true;
        }

        // Record a macro that YARD attaches on a class method or a DSL call, so that later DSL calls in the file match.
        if let Some(idx) = attached
            && process_handlers
            && in_namespace
        {
            let comment_text = self.candidates[idx].comment_text.clone();
            self.record_attached_macro(stmt, &comment_text);
        }

        self.recurse_statement(stmt, in_namespace, process_handlers, stack);
    }

    fn record_attached_macro(&mut self, stmt: Node<'_>, comment_text: &str) {
        match stmt.kind() {
            // `MacroDirective#class_method?` (`lib/yard/tags/directives.rb`) accepts a method of scope `:class`, and a
            // `def` inside `class << self` has that scope too.
            "method" if self.scopes.last() == Some(&true) => {
                if defines_new_macro(comment_text)
                    && let Some(name) = stmt.child_by_field_name("name")
                {
                    self.attached_macros.insert(self.text(name).to_string(), expands_to_directive(comment_text));
                }
            }
            "singleton_method" => {
                let is_class_scope = stmt.child_by_field_name("object").is_some_and(|obj| obj.kind() != "identifier");
                if is_class_scope
                    && defines_new_macro(comment_text)
                    && let Some(name) = stmt.child_by_field_name("name")
                {
                    self.attached_macros.insert(self.text(name).to_string(), expands_to_directive(comment_text));
                }
            }
            "call" | "command_call" => {
                if has_attach_macro_tag(comment_text)
                    && let Some(method_name) = self.call_method_name(stmt)
                {
                    self.attached_macros.insert(method_name.to_string(), expands_to_directive(comment_text));
                }
            }
            _ => {}
        }
    }

    fn recurse_statement<'t>(
        &mut self,
        stmt: Node<'t>,
        in_namespace: bool,
        process_handlers: bool,
        stack: &mut Vec<Task<'t>>,
    ) {
        match stmt.kind() {
            "class" | "singleton_class" | "module" => {
                let next_ns = process_handlers && in_namespace;
                if let Some(body) = stmt.child_by_field_name("body") {
                    let end_line = stmt.end_position().row + 1;
                    self.scopes.push(stmt.kind() == "singleton_class");
                    Self::push_in_order(
                        stack,
                        vec![
                            Task::List { node: body, in_namespace: next_ns, process_handlers: next_ns },
                            Task::Flush { before_line: end_line, in_namespace: next_ns },
                            Task::Leave,
                        ],
                    );
                }
            }
            "method" | "singleton_method" => {
                // `MethodHandler` parses inside the method with `owner = MethodObject`.
                // Handlers marked `namespace_only` stop here.
                if let Some(body) = stmt.child_by_field_name("body") {
                    let end_line = stmt.end_position().row + 1;
                    self.scopes.push(false);
                    Self::push_in_order(
                        stack,
                        vec![
                            Task::List { node: body, in_namespace: false, process_handlers },
                            Task::Flush { before_line: end_line, in_namespace: false },
                            Task::Leave,
                        ],
                    );
                }
            }
            "if" | "unless" | "elsif" => {
                // `ClassConditionHandler` is `namespace_only` (`lib/yard/handlers/ruby/class_condition_handler.rb:14`).
                let inner_handlers = process_handlers && in_namespace;
                let mut tasks = Vec::new();
                if let Some(cons) = stmt.child_by_field_name("consequence") {
                    tasks.push(Task::List { node: cons, in_namespace, process_handlers: inner_handlers });
                }
                if let Some(alt) = stmt.child_by_field_name("alternative") {
                    tasks.push(if alt.kind() == "else" {
                        Task::List { node: alt, in_namespace, process_handlers: inner_handlers }
                    } else {
                        Task::Recurse { node: alt, in_namespace, process_handlers: inner_handlers }
                    });
                }
                Self::push_in_order(stack, tasks);
            }
            "assignment" | "command_assignment" => {
                // `ConstantHandler` parses blocks of `Struct.new` and `Data.define` as namespaces.
                if in_namespace
                    && process_handlers
                    && let Some(left) = stmt.child_by_field_name("left")
                    && Self::is_constant_lhs(left)
                    && let Some(right) = stmt.child_by_field_name("right")
                    && let Some(block) = self.struct_or_data_block(right)
                {
                    stack.push(Task::Block { node: block, in_namespace: true, process_handlers: true });
                }
            }
            "call" | "command_call" => {
                let mut tasks = Vec::new();
                // Decorator calls (`private def ...`) parse inner `def` / `defs` / nested decorators.
                if in_namespace && process_handlers && self.is_decorator_call(stmt) {
                    tasks.push(Task::DecoratorArgs { call: stmt });
                }
                if let Some(block) = stmt.child_by_field_name("block") {
                    // `insert_comments` still consumes comments inside blocks even when YARD runs no handler on them.
                    tasks.push(Task::Block { node: block, in_namespace, process_handlers: false });
                }
                Self::push_in_order(stack, tasks);
            }
            "begin" => {
                let mut cursor = stmt.walk();
                let mut tasks = Vec::new();
                for child in stmt.named_children(&mut cursor) {
                    if !child.is_extra() {
                        tasks.push(if matches!(child.kind(), "rescue" | "else" | "ensure") {
                            Task::CompoundClause { node: child, in_namespace, process_handlers: false }
                        } else {
                            Task::Statement { node: child, in_namespace, process_handlers: false }
                        });
                    }
                }
                Self::push_in_order(stack, tasks);
            }
            "case" | "case_match" | "while" | "until" | "for" => {
                let end_line = stmt.end_position().row + 1;
                Self::push_in_order(
                    stack,
                    vec![
                        Task::Inner { node: stmt, in_namespace },
                        Task::Flush { before_line: end_line, in_namespace: false },
                    ],
                );
            }
            _ => {}
        }
    }

    fn consume_inner_statements<'t>(node: Node<'t>, in_namespace: bool, stack: &mut Vec<Task<'t>>) {
        let mut cursor = node.walk();
        let mut tasks = Vec::new();
        for child in node.named_children(&mut cursor) {
            if child.is_extra() {
                continue;
            }
            match child.kind() {
                "then" | "else" | "do" | "body_statement" | "block_body" => {
                    tasks.push(Task::List { node: child, in_namespace, process_handlers: false });
                }
                "when" | "in_clause" => {
                    if let Some(body) = child.child_by_field_name("body") {
                        tasks.push(Task::List { node: body, in_namespace, process_handlers: false });
                    }
                }
                _ => tasks.push(Task::Inner { node: child, in_namespace }),
            }
        }
        Self::push_in_order(stack, tasks);
    }

    fn visit_block_node<'t>(block: Node<'t>, in_namespace: bool, process_handlers: bool, stack: &mut Vec<Task<'t>>) {
        let end_line = block.end_position().row + 1;
        let mut tasks = Vec::new();
        if let Some(body) = block.child_by_field_name("body") {
            tasks.push(Task::List { node: body, in_namespace, process_handlers });
        }
        tasks.push(Task::Flush { before_line: end_line, in_namespace: in_namespace && process_handlers });
        Self::push_in_order(stack, tasks);
    }

    fn struct_or_data_block<'t>(&self, right: Node<'t>) -> Option<Node<'t>> {
        if !matches!(right.kind(), "call" | "command_call") {
            return None;
        }
        let recv = right.child_by_field_name("receiver")?;
        let meth = right.child_by_field_name("method")?;
        let ok = matches!((self.text(recv), self.text(meth)), ("Struct", "new") | ("Data", "define"));
        if ok { right.child_by_field_name("block") } else { None }
    }

    fn recurse_decorator_args<'t>(&mut self, call: Node<'t>, stack: &mut Vec<Task<'t>>) {
        let Some(args) = call.child_by_field_name("arguments") else { return };
        let mut cursor = args.walk();
        let mut tasks = Vec::new();
        for arg in args.named_children(&mut cursor) {
            match arg.kind() {
                "method" | "singleton_method" => {
                    if let Some(body) = arg.child_by_field_name("body") {
                        tasks.push(Task::List { node: body, in_namespace: false, process_handlers: true });
                        tasks.push(Task::Flush { before_line: arg.end_position().row + 1, in_namespace: false });
                    }
                }
                "call" | "command_call" if self.is_decorator_call(arg) => {
                    tasks.push(Task::DecoratorArgs { call: arg });
                }
                _ => {}
            }
        }
        Self::push_in_order(stack, tasks);
    }

    /// Reports whether `stmt` registers an object docstring or parses a directive on the attached candidate `cand_idx`.
    fn is_doc_target(&self, stmt: Node<'_>, cand_idx: usize, in_namespace: bool) -> bool {
        match stmt.kind() {
            "method" => true,
            "singleton_method" => {
                // `MethodHandler` rejects receiver `ident` (`def obj.foo`).
                stmt.child_by_field_name("object").is_some_and(|obj| obj.kind() != "identifier")
            }
            _ if !in_namespace => false,
            "class" | "module" => true,
            "singleton_class" => {
                // `ClassHandler` ignores `class << self`, and registers `class << Const`.
                stmt.child_by_field_name("value").is_some_and(|val| {
                    let name = self.text(val).trim();
                    name != "self" && name.as_bytes().first().is_some_and(u8::is_ascii_uppercase)
                })
            }
            "assignment" | "command_assignment" => {
                let Some(left) = stmt.child_by_field_name("left") else { return false };
                Self::is_constant_lhs(left) || left.kind() == "class_variable"
            }
            "alias" => {
                // `AliasHandler` fails on global variables (`alias $a $b`).
                let name_ok = stmt.child_by_field_name("name").is_some_and(|n| n.kind() != "global_variable");
                let alias_ok = stmt.child_by_field_name("alias").is_some_and(|n| n.kind() != "global_variable");
                name_ok && alias_ok
            }
            "call" | "command_call" => self.is_call_doc_target(stmt, cand_idx),
            _ => false,
        }
    }

    fn is_constant_lhs(left: Node<'_>) -> bool {
        match left.kind() {
            "constant" => true,
            "scope_resolution" => left.child_by_field_name("name").is_some_and(|n| n.kind() == "constant"),
            _ => false,
        }
    }

    fn call_method_name(&self, call: Node<'_>) -> Option<&'a str> {
        call.child_by_field_name("method").map(|m| self.text(m))
    }

    fn is_decorator_call(&self, call: Node<'_>) -> bool {
        call.child_by_field_name("receiver").is_none()
            && self.call_method_name(call).is_some_and(|name| DECORATOR_METHODS.contains(&name))
    }

    /// Reports whether a `def` appears in the arguments of `call` or in those of a decorator among them.
    /// The search maintains its own stack, because decorators nest as deep as the text extends.
    fn decorator_has_def(&self, call: Node<'_>) -> bool {
        let mut pending = vec![call];
        while let Some(call) = pending.pop() {
            let Some(args) = call.child_by_field_name("arguments") else { continue };
            let mut cursor = args.walk();
            for arg in args.named_children(&mut cursor) {
                match arg.kind() {
                    "method" | "singleton_method" => return true,
                    "call" | "command_call" if self.is_decorator_call(arg) => pending.push(arg),
                    _ => {}
                }
            }
        }
        false
    }

    fn is_call_doc_target(&self, call: Node<'_>, cand_idx: usize) -> bool {
        let Some(method_name) = self.call_method_name(call) else {
            return false;
        };
        let has_receiver = call.child_by_field_name("receiver").is_some();

        // Built-in handlers (`alias_method`, `attr_*`, decorators) match receiverless calls.
        if !has_receiver {
            if method_name == "alias_method" {
                let args = Self::call_args(call);
                return args.len() == 2 && args.iter().all(|&a| Self::is_symbol_or_string(a));
            }
            if ATTRIBUTE_METHODS.contains(&method_name) {
                let mut args = Self::call_args(call);
                if args.is_empty() {
                    return false;
                }
                if method_name == "attr" && args.len() == 2 && matches!(self.text(args[1]), "true" | "false") {
                    args.pop();
                }
                return args.iter().all(|&a| Self::is_symbol_or_string(a));
            }
            if DECORATOR_METHODS.contains(&method_name) {
                return self.decorator_has_def(call);
            }
        }

        // `DSLHandlerMethods#handle_comments` skips `IGNORE_METHODS` regardless of receiver.
        if IGNORE_METHODS.contains(&method_name) {
            return false;
        }

        let cand = &self.candidates[cand_idx];
        // YARD parses any directive inside a DSL comment via `register_docstring(nil)` without a method name or `##`.
        if has_directive(&cand.comment_text) {
            return true;
        }

        let macro_expansion = self.attached_macros.get(method_name).copied();
        // `DSLHandlerMethods#handle_comments` (`lib/yard/handlers/ruby/dsl_handler_methods.rb`) documents a call whose
        // attached macro expands to a directive, whatever its first argument.
        if macro_expansion == Some(true) {
            return true;
        }
        let has_macro = macro_expansion.is_some();
        if !has_macro && !cand.hash_flag && !has_implicit_tag(&cand.comment_text) {
            return false;
        }

        self.dsl_first_arg_is_method_name(call)
    }

    fn call_args(call: Node<'_>) -> Vec<Node<'_>> {
        let Some(args) = call.child_by_field_name("arguments") else {
            return Vec::new();
        };
        let mut cursor = args.walk();
        args.named_children(&mut cursor).filter(|n| !n.is_extra()).collect()
    }

    fn is_symbol_or_string(node: Node<'_>) -> bool {
        match node.kind() {
            "simple_symbol" => true,
            "string" | "delimited_symbol" => {
                let mut cursor = node.walk();
                node.named_children(&mut cursor).all(|c| c.kind() == "string_content")
            }
            _ => false,
        }
    }

    /// Checks `DSLHandlerMethods#method_name` (`lib/yard/handlers/ruby/dsl_handler_methods.rb:59-66`) against
    /// `call_params.first` (`lib/yard/handlers/ruby/base.rb:144-153`).
    fn dsl_first_arg_is_method_name(&self, call: Node<'_>) -> bool {
        let args = Self::call_args(call);
        let extracted = if let Some(&first) = args.first() {
            match first.kind() {
                // In Ripper, `:Foo` has a `:const` child so `jump(:ident, :kw, :tstring_content)` yields `":Foo"`.
                // Only lowercase and operator symbols yield their bare name, which passes `METHODNAMEMATCH`.
                "simple_symbol" => {
                    let raw = self.text(first);
                    let name = raw.strip_prefix(':').unwrap_or(raw);
                    if name.as_bytes().first().is_some_and(u8::is_ascii_uppercase) { raw } else { name }
                }
                "string" | "delimited_symbol" => {
                    let mut cursor = first.walk();
                    let content = first.named_children(&mut cursor).find(|c| c.kind() == "string_content");
                    let has_interp = {
                        let mut c2 = first.walk();
                        first.named_children(&mut c2).any(|c| c.kind() == "interpolation")
                    };
                    if has_interp {
                        return false;
                    }
                    content.map_or("", |c| self.text(c))
                }
                "identifier" => self.text(first),
                _ => return false,
            }
        } else if call.child_by_field_name("arguments").is_none()
            && call.child_by_field_name("receiver").is_some()
            && let Some(block) = call.child_by_field_name("block")
            && let Some(params) = block.child_by_field_name("parameters")
            && let Some(ident) = Self::first_block_param_ident(params)
        {
            // In YARD's Ripper AST (`ast_node.rb:455-462`), a receivered call with no parens and a block puts
            // `do_block` in `self[1 + index_adjust]`, so `call_params.first` reads the first block parameter.
            self.text(ident)
        } else {
            return false;
        };
        METHOD_NAME_RE.is_match(extracted)
    }

    /// Returns the first identifier in `node` or under it, in the order of the text.
    /// The search maintains its own stack, because parameters nest as deep as the text extends.
    fn first_block_param_ident(node: Node<'_>) -> Option<Node<'_>> {
        let mut pending = vec![node];
        while let Some(node) = pending.pop() {
            if node.kind() == "identifier" {
                return Some(node);
            }
            let mut cursor = node.walk();
            let children: Vec<Node<'_>> = node.named_children(&mut cursor).filter(|child| !child.is_extra()).collect();
            pending.extend(children.into_iter().rev());
        }
        None
    }
}

/// Returns the comment pieces of the Ruby source `text`, marking each YARD doc comment with `doc = true`.
/// This drops leading magic comments and marks same-column `#` runs by YARD attachment rules.
pub(super) fn pieces(text: &str) -> Vec<Piece<'_>> {
    let compiled_grammar = compiled_grammar_of(Language::Ruby);
    let source_bytes = text.as_bytes();
    let Some(tree) = parse_tree(Language::Ruby, &compiled_grammar.language, source_bytes) else {
        return Vec::new();
    };
    let root = tree.root_node();
    let nodes =
        filter_magic_comments(text, comment_nodes(root, Language::Ruby, compiled_grammar.query.as_ref(), source_bytes));
    let mut found: Vec<Piece<'_>> =
        nodes.iter().filter_map(|&node| piece(Language::Ruby, text, node, &nodes, ByteOffset::ZERO)).collect();
    let candidates = build_candidates(&found);

    let mut walker = Walker::new(text, candidates);
    walker.run(Task::List { node: root, in_namespace: true, process_handlers: true });
    walker.flush_standalone(usize::MAX, true);

    for cand in walker.candidates {
        if cand.doc {
            for idx in cand.pieces {
                found[idx].is_doc_by_position = true;
            }
        }
    }
    found
}

#[cfg(test)]
mod tests;
