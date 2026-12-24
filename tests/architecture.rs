// SPDX-License-Identifier: MIT
//! This module enforces the ten-layer dependency DAG and the module layout of each rule.
//! It also enforces the layers inside `src/parse/` and the length of each file of production code.

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fs;
use std::ops::Range;
use std::path::{Path, PathBuf};

use proc_macro2::{Delimiter, Group, Ident, LineColumn, Spacing, TokenStream, TokenTree};
use quote::ToTokens;
use syn::ext::IdentExt;
use syn::parse::{ParseStream, Parser};
use syn::spanned::Spanned;
use syn::visit::{self, Visit};
use syn::{AngleBracketedGenericArguments, GenericArgument, Type};

type TestResult<T = ()> = Result<T, Box<dyn Error>>;

const LAYERS: &[(&str, usize)] = &[
    ("text", 0),
    ("outcome", 1),
    ("infra", 2),
    ("parse", 2),
    ("prose", 3),
    ("rules", 4),
    ("settings", 5),
    ("project", 6),
    ("check", 7),
    ("fix", 8),
    ("frontend", 9),
];

/// Each of these folders contains the modules of one layer, and these modules do not use each other.
const LAYER_FOLDERS: &[&str] = &["text", "outcome", "infra", "settings", "check", "frontend"];

/// These are the modules of `src/parse/` with their layers, and a module uses only the modules of lower layers.
/// `src/parse.rs` uses all of them and publishes their names, so it is above them and no module here uses its names.
/// The check reads only paths, so it misses a call of a method that a higher module adds to a type of a lower module.
const PARSE_LAYERS: &[(&str, usize)] = &[
    ("ir", 0),
    ("language", 0),
    ("kind", 1),
    ("pytext", 1),
    ("extract", 2),
    ("ignores", 3),
    ("judge", 3),
    ("line_opening", 3),
    ("nesting", 3),
    ("markdown", 4),
    ("rst", 4),
    ("doc_comments", 5),
    ("document", 5),
    ("tool_directives", 5),
    ("comment_layer", 6),
    ("formats", 6),
    ("plain_comments", 6),
    ("parsed", 7),
];

/// `include!` places the code of each of these files in the module of the parent folder.
const INCLUDED_FILES: &[&str] = &["parse/tool_directives/table.rs"];

const ALLOWED_EDGES: &[(&str, &str)] = &[];

/// The readers share these modules of `src/parse/doc_comments/`.
/// Every other module there except `READER_REGISTRY` is a reader.
/// So a new module counts as a reader until this list names it.
const SHARED_DOC_COMMENT_MODULES: &[&str] = &["clang_lines", "tags"];

/// This module of `src/parse/doc_comments/` registers the readers, so it alone names all of them.
const READER_REGISTRY: &str = "table";

const IGNORED_CRATE_ITEMS: &[&str] = &["compile_regex", "compile_fancy_regex", "compile_bytes_regex", "self"];

const EXPECTED_RULES_FILES: &[&str] = &[
    "aligned.rs",
    "ambiguous_sentence_boundary.rs",
    "ascii.rs",
    "banner.rs",
    "british.rs",
    "capital_start.rs",
    "code_like_comment.rs",
    "comment_annotation.rs",
    "cpp_line_comment.rs",
    "empty_comment.rs",
    "exception_reason.rs",
    "fragment.rs",
    "inline_html.rs",
    "javadoc_markdown_in_html.rs",
    "line_length.rs",
    "malformed_doc_comment.rs",
    "markdown_dialect.rs",
    "marker_space.rs",
    "modals.rs",
    "nesting_depth.rs",
    "one_sentence_per_line.rs",
    "page.rs",
    "report.rs",
    "semicolon.rs",
    "sentence.rs",
    "sentence_length.rs",
    "split_doc_comment.rs",
    "suppression.rs",
    "table.rs",
    "unreadable.rs",
    "unused_suppression.rs",
];

/// A longer file of production code usually contains two parts that can be modules of their own.
const MAX_FILE_LINES: usize = 1000;

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct SourceFile {
    relative_path: PathBuf,
    full_path: PathBuf,
}

/// This struct is one path with the line of its last segment.
struct CodePath {
    line_number: usize,
    segments: Vec<String>,
}

struct PathTreeReading {
    paths: Vec<CodePath>,
    token_count: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PathSite {
    Import,
    /// Parentheses follow the path, so the name in the declaration of a function is such a path too.
    Call,
    Other,
}

/// This struct is one path as the code spells it, such as `super::kind::FileKind`.
struct SpelledPath {
    path: CodePath,
    site: PathSite,
    /// These are the names of each `mod name { ... }` around the path, from the outermost one.
    inline_modules: Vec<String>,
}

fn source_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src")
}

/// Returns each Rust file of the crate: its path relative to `src/`, and its full path.
fn source_files() -> TestResult<Vec<SourceFile>> {
    let root = source_root();
    let mut paths = Vec::new();
    collect_rust_files(&root, &mut paths)?;
    let mut files: Vec<SourceFile> = paths
        .into_iter()
        .map(|full_path| Ok(SourceFile { relative_path: full_path.strip_prefix(&root)?.to_path_buf(), full_path }))
        .collect::<TestResult<_>>()?;
    files.sort();
    Ok(files)
}

fn layer_map() -> BTreeMap<&'static str, usize> {
    LAYERS.iter().copied().collect()
}

fn read_tokens(path: &Path) -> TestResult<TokenStream> {
    tokens_of(&fs::read_to_string(path)?).map_err(|err| format!("{}: {err}", path.display()).into())
}

/// Returns the tokens of `source` without the syntax of the bodies of macros, which `syn` does not parse.
fn tokens_of(source: &str) -> TestResult<TokenStream> {
    Ok(remove_macro_syntax(source.parse()?))
}

/// Returns `tokens` with an identifier for each macro variable and with the content of each repetition in its place.
/// The identifier is the name of no module, so `super::$kind::read` is not a path of a module `kind`.
fn remove_macro_syntax(tokens: TokenStream) -> TokenStream {
    let mut tokens = tokens.into_iter();
    let mut code = Vec::new();
    while let Some(token) = tokens.next() {
        if !is_punct(&token, '$') {
            code.push(token);
            continue;
        }
        match tokens.next() {
            Some(TokenTree::Group(repetition)) if repetition.delimiter() == Delimiter::Parenthesis => {
                code.extend(remove_macro_syntax(repetition.stream()));
                // A separator can precede the operator of the repetition.
                tokens.find(|it| ['*', '+', '?'].iter().any(|operator| is_punct(it, *operator)));
            }
            Some(TokenTree::Ident(variable)) if variable != "crate" => {
                let name = format!("macro_variable_{}", variable.unraw());
                code.push(Ident::new(&name, variable.span()).into());
            }
            other => code.extend(other),
        }
    }
    map_groups(code.into_iter(), remove_macro_syntax)
}

/// Returns `tokens` with the content of each group replaced by the result of `map_content`.
fn map_groups(
    tokens: impl Iterator<Item = TokenTree>,
    map_content: impl Fn(TokenStream) -> TokenStream,
) -> TokenStream {
    tokens
        .map(|token| match token {
            TokenTree::Group(group) => {
                let mut mapped_group = Group::new(group.delimiter(), map_content(group.stream()));
                mapped_group.set_span(group.span());
                mapped_group.into()
            }
            TokenTree::Ident(_) | TokenTree::Punct(_) | TokenTree::Literal(_) => token,
        })
        .collect()
}

/// Returns the tokens in the order of the source, with the tokens of each group in place of the group.
fn flattened_tokens(tokens: TokenStream) -> Vec<TokenTree> {
    tokens
        .into_iter()
        .flat_map(|token| match token {
            TokenTree::Group(group) => flattened_tokens(group.stream()),
            TokenTree::Ident(_) | TokenTree::Punct(_) | TokenTree::Literal(_) => vec![token],
        })
        .collect()
}

fn contains_identifier(tokens: &TokenStream, name: &str) -> bool {
    flattened_tokens(tokens.clone()).iter().any(|token| matches!(token, TokenTree::Ident(ident) if ident == name))
}

fn is_punct(token: &TokenTree, ch: char) -> bool {
    matches!(token, TokenTree::Punct(punct) if punct.as_char() == ch)
}

/// Returns the path of the module in the file `relative_path`, such as `["parse", "extract"]` for `parse/extract.rs`.
fn module_path_of(relative_path: &Path) -> Vec<String> {
    let mut segments: Vec<String> = relative_path
        .with_extension("")
        .components()
        .map(|component| component.as_os_str().to_string_lossy().into_owned())
        .collect();
    let is_included = INCLUDED_FILES.iter().any(|file| Path::new(file) == relative_path);
    if is_included || matches!(segments.last().map(String::as_str), Some("lib" | "main")) {
        segments.pop();
    }
    segments
}

fn starts_with_path_separator(tokens: &[TokenTree]) -> bool {
    matches!(tokens, [TokenTree::Punct(first), second, ..]
        if first.as_char() == ':' && first.spacing() == Spacing::Joint && is_punct(second, ':'))
}

/// Reads the path at the start of `tokens`, and each path of the groups in braces of a `use` declaration.
/// A name after `as` is an alias and not a path.
fn read_path_tree(tokens: &[TokenTree]) -> PathTreeReading {
    let mut segments = Vec::new();
    let mut line_number = 0;
    let mut cursor = if starts_with_path_separator(tokens) { 2 } else { 0 };
    loop {
        match tokens.get(cursor) {
            Some(TokenTree::Group(group)) if group.delimiter() == Delimiter::Brace => {
                let members: Vec<TokenTree> = group.stream().into_iter().collect();
                let mut paths: Vec<CodePath> = members
                    .split(|token| is_punct(token, ','))
                    .flat_map(|member| read_path_tree(member).paths)
                    .collect();
                for path in &mut paths {
                    path.segments.splice(0..0, segments.iter().cloned());
                }
                return PathTreeReading { paths, token_count: cursor + 1 };
            }
            Some(token) if matches!(token, TokenTree::Ident(_)) || is_punct(token, '*') => {
                segments.push(token.to_string());
                line_number = token.span().start().line;
                cursor += 1;
            }
            _ => break,
        }
        // The `::` before generic arguments ends the names of the path.
        if !starts_with_path_separator(&tokens[cursor..]) || tokens.get(cursor + 2).is_some_and(|it| is_punct(it, '<'))
        {
            break;
        }
        cursor += 2;
    }
    let paths = if segments.is_empty() { Vec::new() } else { vec![CodePath { line_number, segments }] };
    PathTreeReading { paths, token_count: cursor }
}

/// Returns each path that a `use` declaration imports, that a call names, or that contains a `::`.
/// `syn` does not parse the arguments of a macro, so this function reads tokens and finds the paths there too.
fn spelled_paths(tokens: TokenStream) -> Vec<SpelledPath> {
    let mut paths = Vec::new();
    collect_spelled_paths(tokens, &[], &mut paths);
    paths
}

fn collect_spelled_paths(tokens: TokenStream, inline_modules: &[String], paths: &mut Vec<SpelledPath>) {
    let tokens: Vec<TokenTree> = tokens.into_iter().collect();
    let spell = |path, site| SpelledPath { path, site, inline_modules: inline_modules.to_vec() };
    let mut cursor = 0;
    while cursor < tokens.len() {
        cursor += match &tokens[cursor..] {
            // The path of a visibility, such as `pub(in crate::parse)`, uses no module.
            [TokenTree::Ident(keyword), TokenTree::Group(restriction), ..]
                if keyword == "pub" && is_path_restriction(restriction) =>
            {
                2
            }
            [TokenTree::Ident(keyword), TokenTree::Ident(name), TokenTree::Group(body), ..] if keyword == "mod" => {
                collect_spelled_paths(body.stream(), &[inline_modules, &[name.to_string()]].concat(), paths);
                3
            }
            [TokenTree::Group(group), ..] => {
                collect_spelled_paths(group.stream(), inline_modules, paths);
                1
            }
            [TokenTree::Ident(keyword), declaration @ ..] if keyword == "use" => {
                let tree = read_path_tree(declaration);
                paths.extend(tree.paths.into_iter().map(|path| spell(path, PathSite::Import)));
                1 + tree.token_count
            }
            path_start @ [TokenTree::Ident(_), ..] => {
                let tree = read_path_tree(path_start);
                let site = match path_start.get(tree.token_count) {
                    Some(TokenTree::Group(group)) if group.delimiter() == Delimiter::Parenthesis => PathSite::Call,
                    _ => PathSite::Other,
                };
                let is_name = |path: &CodePath| site == PathSite::Other && path.segments.len() == 1;
                paths.extend(tree.paths.into_iter().filter(|path| !is_name(path)).map(|path| spell(path, site)));
                tree.token_count
            }
            _ => 1,
        };
    }
}

fn is_path_restriction(restriction: &Group) -> bool {
    matches!(restriction.stream().into_iter().next(), Some(TokenTree::Ident(keyword)) if keyword == "in")
}

/// Returns each path of `tokens` that starts with `crate`, `self` or `super`, resolved from the root of the crate.
/// `module` is the path of the module that the file contains.
/// A `super` in an inline module counts from that inline module.
fn crate_paths(tokens: TokenStream, module: &[String]) -> Vec<CodePath> {
    spelled_paths(tokens)
        .into_iter()
        .filter_map(|SpelledPath { path, inline_modules, .. }| {
            let mut segments = match path.segments.first()?.as_str() {
                "crate" => Vec::new(),
                "self" | "super" => [module, &inline_modules].concat(),
                _ => return None,
            };
            for segment in path.segments {
                match segment.as_str() {
                    "crate" | "self" => {}
                    "super" => {
                        segments.pop();
                    }
                    _ => segments.push(segment),
                }
            }
            Some(CodePath { line_number: path.line_number, segments })
        })
        .collect()
}

/// Returns the module that `path` uses: a top-level module, or a module of a layer folder, such as `infra::git`.
fn layered_module_of(path: &CodePath) -> Option<String> {
    let top_module = path.segments.first().filter(|name| !IGNORED_CRATE_ITEMS.contains(&name.as_str()))?;
    match path.segments.get(1) {
        Some(module) if LAYER_FOLDERS.contains(&top_module.as_str()) => Some(format!("{top_module}::{module}")),
        _ => Some(top_module.clone()),
    }
}

/// This struct is the code of one file without the code that only a build of the tests contains.
struct ProductionCode {
    tokens: TokenStream,
    /// These modules have files of their own, and only a build of the tests declares them.
    test_module_names: Vec<String>,
}

/// This visitor finds the nodes with the attribute `#[cfg(test)]`.
/// The arguments of a macro and the nodes that the visitor does not visit count as production code.
/// So the layer check of `src/parse/` can report a path of test code there.
#[derive(Default)]
struct TestCodeVisitor {
    ranges: Vec<Range<LineColumn>>,
}

impl TestCodeVisitor {
    /// Returns true if `node` is test code, and in that case records the range of `node`.
    fn record_test_code(&mut self, node: &impl ToTokens) -> bool {
        let is_test_code = has_test_attribute(node.to_token_stream());
        if is_test_code {
            self.ranges.push(node.span().start()..node.span().end());
        }
        is_test_code
    }
}

/// Reports whether `tokens` are those of `cfg(test)`, without the parentheses.
fn is_test_condition(tokens: &[TokenTree]) -> bool {
    matches!(tokens, [TokenTree::Ident(name), TokenTree::Ident(condition)] if name == "cfg" && condition == "test")
}

/// Reports whether `#[cfg(test)]` is one of the attributes at the start of `node`.
fn has_test_attribute(node: TokenStream) -> bool {
    let mut tokens = node.into_iter();
    while let (Some(first), Some(TokenTree::Group(attribute))) = (tokens.next(), tokens.next()) {
        if !is_punct(&first, '#') {
            return false;
        }
        if is_test_condition(&flattened_tokens(attribute.stream())) {
            return true;
        }
    }
    false
}

macro_rules! visit_outside_test_code {
    ($($visit_node:ident($node:ty);)*) => {
        $(fn $visit_node(&mut self, node: &'ast $node) {
            if !self.record_test_code(node) {
                visit::$visit_node(self, node);
            }
        })*
    };
}

impl<'ast> Visit<'ast> for TestCodeVisitor {
    visit_outside_test_code! {
        visit_arm(syn::Arm);
        visit_expr(syn::Expr);
        visit_field(syn::Field);
        visit_field_pat(syn::FieldPat);
        visit_field_value(syn::FieldValue);
        visit_fn_arg(syn::FnArg);
        visit_foreign_item(syn::ForeignItem);
        visit_generic_param(syn::GenericParam);
        visit_impl_item(syn::ImplItem);
        visit_item(syn::Item);
        visit_stmt(syn::Stmt);
        visit_trait_item(syn::TraitItem);
        visit_variant(syn::Variant);
    }
}

fn production_code_of(tokens: TokenStream) -> TestResult<ProductionCode> {
    let file: syn::File = syn::parse2(tokens.clone())?;
    let mut visitor = TestCodeVisitor::default();
    visitor.visit_file(&file);
    let test_module_names = file
        .items
        .iter()
        .filter_map(|item| if let syn::Item::Mod(module) = item { Some(module) } else { None })
        .filter(|module| module.content.is_none() && has_test_attribute(module.to_token_stream()))
        .map(|module| module.ident.to_string())
        .collect();
    Ok(ProductionCode { tokens: tokens_outside(tokens, &visitor.ranges), test_module_names })
}

fn tokens_outside(tokens: TokenStream, ranges: &[Range<LineColumn>]) -> TokenStream {
    let is_outside = |token: &TokenTree| !ranges.iter().any(|range| range.contains(&token.span().start()));
    map_groups(tokens.into_iter().filter(is_outside), |content| tokens_outside(content, ranges))
}

fn collect_rust_files(dir: &Path, paths: &mut Vec<PathBuf>) -> TestResult {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            collect_rust_files(&path, paths)?;
        } else if path.extension().and_then(|ext| ext.to_str()) == Some("rs") {
            paths.push(path);
        }
    }
    Ok(())
}

#[test]
fn all_top_level_modules_are_layered() -> TestResult {
    let root = source_root();
    let expected: BTreeSet<String> = layer_map().keys().map(|name| (*name).to_string()).collect();
    let mut actual = BTreeSet::new();
    for entry in fs::read_dir(&root)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if entry.file_type()?.is_dir() {
            actual.insert(name);
        } else if let Some(stem) = name.strip_suffix(".rs")
            && stem != "lib"
            && stem != "main"
        {
            actual.insert(stem.to_string());
        }
    }
    assert_eq!(actual, expected, "top-level modules under src/ diverge from DAG layer table");
    Ok(())
}

#[test]
fn crate_dependencies_form_strict_unidirectional_dag() -> TestResult {
    let layers = layer_map();
    let mut violations = Vec::new();
    for file in source_files()? {
        let relative_path = file.relative_path.as_path();
        if relative_path == Path::new("lib.rs") || relative_path == Path::new("main.rs") {
            continue;
        }
        let mut path_names =
            relative_path.components().map(|component| component.as_os_str().to_string_lossy().into_owned());
        let first = path_names.next().ok_or("empty relative path")?;
        let source_top_module = first.strip_suffix(".rs").unwrap_or(&first).to_string();
        // A file in a layer folder belongs to its module, such as `infra::git` for `infra/git.rs`.
        let source_module = match path_names.next() {
            Some(second) if LAYER_FOLDERS.contains(&source_top_module.as_str()) => {
                format!("{source_top_module}::{}", second.strip_suffix(".rs").unwrap_or(&second))
            }
            _ => source_top_module.clone(),
        };
        let Some(&source_layer) = layers.get(source_top_module.as_str()) else {
            violations.push(format!("{}: unlayered top-level module {source_top_module}", relative_path.display()));
            continue;
        };
        let tokens = read_tokens(&file.full_path)?;
        for path in crate_paths(tokens, &module_path_of(relative_path)) {
            let line_number = path.line_number;
            if path.segments.is_empty() {
                violations.push(format!("{}:{line_number}: names the root of the crate", relative_path.display()));
            }
            let Some(target) = layered_module_of(&path) else {
                continue;
            };
            let target_top_module = target.split("::").next().unwrap_or(&target);
            if target == source_module || ALLOWED_EDGES.contains(&(source_module.as_str(), target.as_str())) {
                continue;
            }
            let is_folder_root = source_module == source_top_module;
            if target_top_module == source_top_module && LAYER_FOLDERS.contains(&target_top_module) && !is_folder_root {
                violations.push(format!(
                    "{}:{line_number}: forbidden dependency {source_module} -> {target}, two modules of one layer folder",
                    relative_path.display()
                ));
                continue;
            }
            if target_top_module == source_top_module {
                continue;
            }
            match layers.get(target_top_module) {
                Some(&target_layer) if target_layer < source_layer => {}
                Some(&target_layer) => violations.push(format!(
                    "{}:{line_number}: forbidden dependency {source_module}(L{source_layer}) -> {target}(L{target_layer})",
                    relative_path.display()
                )),
                None => violations.push(format!(
                    "{}:{line_number}: {source_module}(L{source_layer}) references unknown crate module {target}",
                    relative_path.display()
                )),
            }
        }
    }
    assert!(violations.is_empty(), "DAG layer violations found:\n{}", violations.join("\n"));
    Ok(())
}

/// The tests of a module read whole files through `parse`, so this test reads only the code of the production build.
#[test]
fn the_modules_of_the_parse_layer_use_only_modules_of_lower_layers() -> TestResult {
    let layers: BTreeMap<&str, usize> = PARSE_LAYERS.iter().copied().collect();
    let mut production_files = Vec::new();
    let mut test_module_paths: BTreeSet<Vec<String>> = BTreeSet::new();
    for file in source_files()? {
        let module = module_path_of(&file.relative_path);
        if module.first().is_none_or(|name| name != "parse") {
            continue;
        }
        let ProductionCode { tokens, test_module_names } = production_code_of(read_tokens(&file.full_path)?)
            .map_err(|err| format!("{}: {err}", file.relative_path.display()))?;
        test_module_paths.extend(test_module_names.into_iter().map(|name| [module.clone(), vec![name]].concat()));
        production_files.push((file.relative_path, module, tokens));
    }
    production_files.retain(|(_, module, _)| !test_module_paths.iter().any(|test_path| module.starts_with(test_path)));

    let modules: BTreeSet<&str> =
        production_files.iter().filter_map(|(_, module, _)| module.get(1).map(String::as_str)).collect();
    assert_eq!(modules, layers.keys().copied().collect(), "the modules of src/parse/ diverge from PARSE_LAYERS");

    let mut violations = Vec::new();
    for (relative_path, module, tokens) in production_files {
        let Some(source_module) = module.get(1) else {
            continue;
        };
        for path in crate_paths(tokens, &module).iter().filter(|path| path.segments.first() == module.first()) {
            let used_name = path.segments.get(1).map_or("parse", String::as_str);
            let is_lower = layers.get(used_name).is_some_and(|layer| *layer < layers[source_module.as_str()]);
            if used_name != source_module && !is_lower {
                violations.push(format!(
                    "{}:{}: {source_module} uses {}",
                    relative_path.display(),
                    path.line_number,
                    path.segments.join("::")
                ));
            }
        }
    }
    assert!(violations.is_empty(), "layer violations inside src/parse/ found:\n{}", violations.join("\n"));
    Ok(())
}

#[test]
fn a_crate_path_resolves_groups_super_and_inline_modules() -> TestResult {
    let module = ["parse".to_string(), "extract".to_string(), "doc".to_string()];
    let paths_of = |source: &str| -> TestResult<Vec<String>> {
        Ok(crate_paths(tokens_of(source)?, &module).into_iter().map(|path| path.segments.join("::")).collect())
    };
    assert_eq!(paths_of("use crate::parse::kind::FileKind as Kind;")?, ["parse::kind::FileKind"]);
    assert_eq!(paths_of("use super::{go, super_run};")?, ["parse::extract::go", "parse::extract::super_run"]);
    assert_eq!(paths_of("super :: super\n:: ir::map::Place::new(x)")?, ["parse::ir::map::Place::new"]);
    assert_eq!(
        paths_of("use crate::{a::{self, b as c}, d::*};\nlet x = self::e::<T>();")?,
        ["a", "a::b", "d::*", "parse::extract::doc::e"]
    );
    assert_eq!(
        paths_of("mod inner { use super::f; }\nuse super::g;")?,
        ["parse::extract::doc::f", "parse::extract::g"]
    );
    assert_eq!(paths_of("pub(in crate::parse) fn f(&self) { self.super_run(); }")?, [""; 0]);
    assert_eq!(paths_of("use self::super::{super::kind::A as B};")?, ["parse::kind::A"]);
    assert_eq!(paths_of("use super::super as layer; use super as folder;")?, ["parse", "parse::extract"]);
    assert_eq!(paths_of("use crate as root;")?, [""]);
    assert_eq!(
        paths_of("assert_eq!(super::a(), [crate::b::C, \"crate::d::e\"]); // crate::f::g")?,
        ["parse::extract::a", "b::C"]
    );
    assert_eq!(
        paths_of("macro_rules! m { ($a:ident) => { $crate::b(); super::$a::c() }; }")?,
        ["b", "parse::extract::macro_variable_a::c"]
    );
    assert_eq!(
        paths_of("macro_rules! m { () => { use super::{$($a,)* b}; } }")?,
        ["parse::extract::macro_variable_a", "parse::extract::b"]
    );
    let line_numbers: Vec<usize> = crate_paths(tokens_of("\nuse crate::{\n    a,\n    b,\n};\ncrate::c()")?, &module)
        .iter()
        .map(|path| path.line_number)
        .collect();
    assert_eq!(line_numbers, [3, 4, 6]);
    Ok(())
}

#[test]
fn the_production_code_contains_no_test_item() -> TestResult {
    for (source, production_code) in [
        ("#[cfg(test)]\nuse a::{b, c};\nuse d;", "use d;"),
        ("#[cfg(test)] #[must_use] pub fn f(a: [u8; 2]) -> A { g(); } fn h() {}", "fn h() {}"),
        ("#[must_use] #[cfg(test)] fn f() {} fn h() {}", "fn h() {}"),
        ("struct S { #[cfg(test)] a: F<X, Y>, b: B }", "struct S { , b: B }"),
        ("fn c() { S { #[cfg(test)] a: f(x, y), b } }", "fn c() { S { , b } }"),
        ("fn c() { #[cfg(test)] check(a, { b }); c() }", "fn c() { c() }"),
        ("fn c() { #[cfg(test)] let a = { b }; c() }", "fn c() { c() }"),
        ("enum E { #[cfg(test)] A(X), B }", "enum E { , B }"),
        ("impl S { #[cfg(test)] fn f() {} fn g() {} }", "impl S { fn g() {} }"),
        ("#[cfg(test)] const A: S = S { b }; fn c() {}", "fn c() {}"),
        ("#[cfg(test)] pub(in crate::a) const fn f<A, B>() { b } fn c() {}", "fn c() {}"),
        ("#[cfg(test)] impl<A, B> S<A, B> { fn f() {} } fn c() {}", "fn c() {}"),
        ("#[cfg(test)] impl S<'static> { fn f() {} } fn c() {}", "fn c() {}"),
        ("fn c() { [#[cfg(test)] a::B, b]; }", "fn c() { [, b]; }"),
        ("fn c(#[cfg(test)] a: A, b: B) {}", "fn c(, b: B) {}"),
        ("#[cfg(not(test))] fn f() {}", "#[cfg(not(test))] fn f() {}"),
    ] {
        let tokens = production_code_of(tokens_of(source)?)?.tokens;
        assert_eq!(tokens.to_string(), production_code.parse::<TokenStream>()?.to_string(), "{source}");
    }
    let declarations = "#[cfg(test)]\npub(crate) mod cases;\n#[cfg(test)]\nmod tests { fn f() {} }\nmod real;";
    assert_eq!(production_code_of(tokens_of(declarations)?)?.test_module_names, ["cases"]);
    Ok(())
}

/// Returns the line number of each path of `tokens` that names the module `name`, also in a `use` declaration.
/// A variable, a method or a `mod` declaration of that name is not such a path.
fn module_path_lines(tokens: TokenStream, name: &str) -> Vec<usize> {
    spelled_paths(tokens)
        .into_iter()
        .filter(|spelled| spelled.site == PathSite::Import || spelled.path.segments.len() > 1)
        .filter(|spelled| spelled.path.segments.iter().any(|segment| segment == name))
        .map(|spelled| spelled.path.line_number)
        .collect()
}

#[test]
fn a_module_path_counts_each_form_of_path_and_skips_other_names() -> TestResult {
    for source in [
        "super::super::javadoc::read(x)",
        "use super::javadoc;",
        "use super::{\n    tags, javadoc,\n};",
        "use crate::parse::doc_comments::{tags, javadoc as java};",
        "javadoc :: read(x)",
    ] {
        assert_eq!(module_path_lines(tokens_of(source)?, "javadoc").len(), 1, "{source}");
    }
    for source in ["let javadoc = 1;", "self.javadoc(x)", "mod javadoc;", "use super::javadoc_tags;"] {
        assert_eq!(module_path_lines(tokens_of(source)?, "javadoc"), [0usize; 0], "{source}");
    }
    assert_eq!(module_path_lines(tokens_of("use a::b;\n\nfn f() { javadoc::read() }")?, "javadoc"), [3]);
    Ok(())
}

/// Each reader follows a doc tool of its own, so a change for one tool must not change what another reader reads.
/// Code that follows the parser of Markdown or a rule of Tersely belongs to a shared module instead.
#[test]
fn no_doc_comment_reader_uses_another_reader() -> TestResult {
    let folder = Path::new("parse/doc_comments");
    let module_of = |relative_path: &Path| -> Option<String> {
        let first = relative_path.strip_prefix(folder).ok()?.components().next()?;
        let name = first.as_os_str().to_string_lossy();
        Some(name.strip_suffix(".rs").unwrap_or(&name).to_string())
    };
    let files = source_files()?;
    let modules: BTreeSet<String> = files.iter().filter_map(|file| module_of(&file.relative_path)).collect();
    let non_readers: BTreeSet<&str> =
        SHARED_DOC_COMMENT_MODULES.iter().copied().chain(std::iter::once(READER_REGISTRY)).collect();
    for name in &non_readers {
        assert!(modules.contains(*name), "src/{} contains no module {name}", folder.display());
    }
    let readers: Vec<&String> = modules.iter().filter(|module| !non_readers.contains(module.as_str())).collect();
    let mut violations = Vec::new();
    for file in &files {
        let module = module_of(&file.relative_path);
        let is_folder_root = file.relative_path == folder.with_extension("rs");
        if module.as_deref() == Some(READER_REGISTRY) || (module.is_none() && !is_folder_root) {
            continue;
        }
        let tokens = read_tokens(&file.full_path)?;
        for reader in readers.iter().filter(|reader| module.as_ref() != Some(**reader)) {
            for line_number in module_path_lines(tokens.clone(), reader) {
                violations.push(format!("{}:{line_number}: uses the reader {reader}", file.relative_path.display()));
            }
        }
    }
    assert!(violations.is_empty(), "dependencies on another reader found:\n{}", violations.join("\n"));
    Ok(())
}

/// Returns the paths of the files that contain code of other projects, from the root of the repository.
fn ported_files() -> TestResult<BTreeSet<PathBuf>> {
    let ports_table: toml::Table = include_str!("licenses/ports.toml").parse()?;
    let ports = ports_table["port"].as_array().ok_or("`port` is not an array")?;
    let files = ports.iter().filter_map(|port| port.get("files")?.as_array()).flatten();
    Ok(files.filter_map(|file| file.as_str().map(PathBuf::from)).collect())
}

#[test]
fn no_file_of_production_code_exceeds_the_line_limit() -> TestResult {
    // A port retains the structure of its upstream, so that a reader can compare the two.
    let ported_files = ported_files()?;
    let mut long_files = Vec::new();
    for file in source_files()? {
        let is_ported = ported_files.contains(&Path::new("src").join(&file.relative_path));
        if is_ported || file.relative_path.ends_with("tests.rs") {
            continue;
        }
        let line_count = fs::read_to_string(&file.full_path)?.lines().count();
        if line_count > MAX_FILE_LINES {
            long_files.push(format!("{}: {line_count} lines", file.relative_path.display()));
        }
    }
    assert!(long_files.is_empty(), "split these files into modules:\n{}", long_files.join("\n"));
    Ok(())
}

#[test]
fn rules_directory_has_one_file_per_rule() -> TestResult {
    let root = source_root();
    let expected: BTreeSet<String> = EXPECTED_RULES_FILES.iter().map(|name| (*name).to_string()).collect();
    let mut actual = BTreeSet::new();
    for entry in fs::read_dir(root.join("rules"))? {
        let entry = entry?;
        assert!(entry.file_type()?.is_file(), "unexpected subdirectory under src/rules/");
        actual.insert(entry.file_name().to_string_lossy().into_owned());
    }
    assert_eq!(actual, expected, "src/rules/ does not match expected one-file-per-rule layout");
    Ok(())
}

#[test]
fn no_file_contains_unsafe_code() -> TestResult {
    let mut offenders = Vec::new();
    for file in source_files()? {
        let tokens = read_tokens(&file.full_path)?;
        if contains_identifier(&tokens, "unsafe") || contains_identifier(&tokens, "unsafe_code") {
            offenders.push(file.relative_path.display().to_string());
        }
    }
    assert!(offenders.is_empty(), "unexpected unsafe code: {}", offenders.join(", "));
    Ok(())
}

#[test]
fn git_subprocess_is_isolated_to_git_module() -> TestResult {
    let allowed = Path::new("infra/git.rs");
    let mut offenders = Vec::new();
    for file in source_files()? {
        if file.relative_path.as_path() == allowed {
            continue;
        }
        let tokens = read_tokens(&file.full_path)?;
        if spelled_paths(tokens)
            .iter()
            .any(|spelled| spelled.path.segments.ends_with(&["Command", "new"].map(str::to_string)))
        {
            offenders.push(file.relative_path.display().to_string());
        }
    }
    assert!(offenders.is_empty(), "unexpected Command::new outside infra/git.rs: {}", offenders.join(", "));
    Ok(())
}

fn calls_macro(tokens: TokenStream, names: &[&str]) -> bool {
    let tokens: Vec<TokenTree> = tokens.into_iter().collect();
    let is_call = |window: &[TokenTree]| {
        matches!(window, [TokenTree::Ident(ident), bang, TokenTree::Group(_)]
            if is_punct(bang, '!') && names.iter().any(|name| ident == name))
    };
    tokens.windows(3).any(is_call)
        || tokens.iter().any(|token| matches!(token, TokenTree::Group(group) if calls_macro(group.stream(), names)))
}

#[test]
fn a_macro_call_counts_in_the_arguments_of_a_macro_and_an_operator_does_not() -> TestResult {
    for source in ["fn f() { println!(\"a\"); }", "m!({ std::print!(a) })"] {
        assert!(calls_macro(tokens_of(source)?, &["println", "print"]), "{source}");
    }
    for source in ["if print != quiet {}", "p.print(!quiet)", "if print { !x }", "my_print!(a)", "f(\"print!()\")"] {
        assert!(!calls_macro(tokens_of(source)?, &["println", "print"]), "{source}");
    }
    Ok(())
}

#[test]
fn non_cli_modules_do_not_print_to_stdout_or_stderr() -> TestResult {
    let mut offenders = Vec::new();
    for file in source_files()? {
        let relative_path = file.relative_path.as_path();
        if relative_path == Path::new("main.rs") || relative_path.starts_with("frontend/cli") {
            continue;
        }
        let tokens = read_tokens(&file.full_path)?;
        if calls_macro(tokens, &["println", "print", "eprintln", "eprint"]) {
            offenders.push(relative_path.display().to_string());
        }
    }
    assert!(offenders.is_empty(), "non-CLI module prints to stdout/stderr: {}", offenders.join(", "));
    Ok(())
}

#[test]
fn cli_layer_delegates_check_msg_to_domain_layer() -> TestResult {
    let tokens = read_tokens(&source_root().join("frontend/cli/check_msg.rs"))?;
    let paths = crate_paths(tokens, &module_path_of(Path::new("frontend/cli/check_msg.rs")));
    assert!(
        paths.iter().any(|path| path.segments.starts_with(&["check", "commit_msg"].map(str::to_string))),
        "frontend/cli/check_msg.rs must delegate to crate::check::commit_msg"
    );
    assert!(
        !paths.iter().any(|path| path.segments.first().is_some_and(|name| name == "rules")),
        "frontend/cli/check_msg.rs must not evaluate rules directly"
    );
    Ok(())
}

fn has_string_result_error(tokens: TokenStream) -> bool {
    let tokens: Vec<TokenTree> = tokens.into_iter().collect();
    tokens.iter().enumerate().any(|(i, token)| match token {
        TokenTree::Group(group) => has_string_result_error(group.stream()),
        TokenTree::Ident(ident) if ident == "Result" => {
            let is_string = |argument: &GenericArgument| {
                matches!(argument, GenericArgument::Type(Type::Path(error)) if error.path.is_ident("String"))
            };
            generic_arguments_of(&tokens[i + 1..]).is_some_and(|it| it.args.iter().nth(1).is_some_and(is_string))
        }
        TokenTree::Ident(_) | TokenTree::Punct(_) | TokenTree::Literal(_) => false,
    })
}

/// Parses the generic arguments at the start of `tokens`.
fn generic_arguments_of(tokens: &[TokenTree]) -> Option<AngleBracketedGenericArguments> {
    let parse_prefix = |input: ParseStream<'_>| {
        let arguments = input.parse()?;
        input.parse::<TokenStream>()?;
        Ok(arguments)
    };
    parse_prefix.parse2(tokens.iter().cloned().collect()).ok()
}

#[test]
fn a_string_error_counts_in_each_form_of_result() -> TestResult {
    for source in [
        "fn f() -> Result<(), String> {}",
        "type R = io::Result<HashMap<A, B>, String>;",
        "m!(Ok::<_, E>(1), Result::<fn() -> A, String>::Ok(a));",
        "macro_rules! m { ($t:ty) => { fn f() -> Result<Vec<$t>, String> {} }; }",
        "macro_rules! m { ($($type:ty),*) => { fn f() -> Result<($($type,)*), String> {} }; }",
    ] {
        assert!(has_string_result_error(tokens_of(source)?), "{source}");
    }
    for source in ["fn f() -> Result<String> {}", "type R = Result<(A, String), E>;", "type R = MyResult<A, String>;"] {
        assert!(!has_string_result_error(tokens_of(source)?), "{source}");
    }
    Ok(())
}

/// Reports whether `paths` name the function `git::git`, or call a function `git`.
/// An associated function, such as `Error::git`, is not such a function.
fn uses_raw_git(paths: &[SpelledPath]) -> bool {
    paths.iter().any(|SpelledPath { path, site, .. }| match path.segments.as_slice() {
        [.., parent, name] if name == "git" => {
            parent == "git" || (*site == PathSite::Call && !parent.starts_with(|ch: char| ch.is_ascii_uppercase()))
        }
        [name] => name == "git" && *site == PathSite::Call,
        _ => false,
    })
}

#[test]
fn a_raw_git_use_counts_each_path_of_the_function_and_skips_other_functions() -> TestResult {
    for source in ["let x = git(args);", "crate::git::git (args)", "vcs::git(args)", "use crate::git::{git, root};"] {
        assert!(uses_raw_git(&spelled_paths(tokens_of(source)?)), "{source}");
    }
    for source in ["Err(Error::git(message))", "digit(x)", "use crate::git::git_root;", "use crate::git;"] {
        assert!(!uses_raw_git(&spelled_paths(tokens_of(source)?)), "{source}");
    }
    Ok(())
}

#[test]
fn cli_layer_delegates_fix_diff_and_rule_docs_to_domain_layers() -> TestResult {
    let root = source_root();
    for file in source_files()? {
        if !file.relative_path.starts_with("frontend/cli") {
            continue;
        }
        let tokens = read_tokens(&file.full_path)?;
        assert!(
            !uses_raw_git(&spelled_paths(tokens)),
            "{} must not call raw git::git directly",
            file.relative_path.display()
        );
    }

    assert!(
        !contains_identifier(&read_tokens(&root.join("frontend/cli/check.rs"))?, "FIX_ROUNDS"),
        "frontend/cli/check.rs must not own fix convergence loops"
    );

    let rules_tokens = read_tokens(&root.join("frontend/cli/rules.rs"))?;
    let rules_paths = crate_paths(rules_tokens, &module_path_of(Path::new("frontend/cli/rules.rs")));
    assert!(
        !rules_paths.iter().any(|path| path.segments.first().is_some_and(|name| name == "prose")),
        "frontend/cli/rules.rs must delegate rule catalog and docs to crate::rules"
    );
    Ok(())
}

#[test]
fn crate_apis_do_not_use_string_errors() -> TestResult {
    let mut offenders = Vec::new();
    for file in source_files()? {
        let tokens = read_tokens(&file.full_path)?;
        if has_string_result_error(tokens) {
            offenders.push(file.relative_path.display().to_string());
        }
    }
    assert!(offenders.is_empty(), "crate APIs still return Result<..., String>: {}", offenders.join(", "));
    Ok(())
}

#[test]
fn doc_syntax_and_split_rules_remain_decoupled_from_language_grammars() -> TestResult {
    let root = source_root();
    for relative in ["parse/extract/doc.rs", "parse/extract/split.rs"] {
        assert!(
            !contains_identifier(&read_tokens(&root.join(relative))?, "Language"),
            "{relative} must read DocSyntax or SplitRule instead of matching on Language"
        );
    }
    let language_tokens = read_tokens(&root.join("parse/language.rs"))?;
    assert!(
        !contains_identifier(&language_tokens, "DocSyntax") && !contains_identifier(&language_tokens, "DocMarks"),
        "parse/language.rs must define language grammars without doc-tool rules"
    );
    Ok(())
}
