// SPDX-License-Identifier: MIT
//! Defines supported programming languages, Tree-sitter grammar caches, and fallback lexer specs.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::OnceLock;

use tree_sitter::{Language, Query};

use crate::paths::fnmatchcase;

/// Lexical rules for fallback comment scanning in files without a tree-sitter grammar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Syntax {
    pub(super) line: Option<&'static str>,
    pub(super) blocks: &'static [(&'static str, &'static str)],
    pub(super) quotes: &'static str,
    pub(super) chars: bool,
    pub(super) one_line_quotes: bool,
}

const C_BLOCK: &[(&str, &str)] = &[("/*", "*/")];
const SVELTE_BLOCKS: &[(&str, &str)] = &[("/*", "*/"), ("<!--", "-->")];

/// Fallback comment syntaxes indexed by path glob patterns.
const SYNTAXES: &[(&[&str], Syntax)] = &[
    (
        &["*.rs", "*.hpp", "*.cpp", "*.h"],
        Syntax { line: Some("//"), blocks: C_BLOCK, quotes: "\"", chars: true, one_line_quotes: false },
    ),
    (
        &["*.ts", "*.js", "*.mjs"],
        Syntax { line: Some("//"), blocks: C_BLOCK, quotes: "\"'`", chars: false, one_line_quotes: false },
    ),
    (
        &["*.svelte"],
        Syntax { line: Some("//"), blocks: SVELTE_BLOCKS, quotes: "\"'`", chars: false, one_line_quotes: false },
    ),
    (&["*.css"], Syntax { line: None, blocks: C_BLOCK, quotes: "\"'", chars: false, one_line_quotes: false }),
    (
        &["*.sh", "*.jl", "*CMakeLists.txt", "*.Containerfile", "*Dockerfile", "*.toml", "*.yml", "*.yaml"],
        Syntax { line: Some("#"), blocks: &[], quotes: "\"'", chars: false, one_line_quotes: true },
    ),
    (
        &[".clang-format", "*.clang-tidy", ".clangd"],
        Syntax { line: Some("#"), blocks: &[], quotes: "\"'", chars: false, one_line_quotes: true },
    ),
    (
        &[".gitignore", ".dockerignore", "*.prettierignore", "*.vscodeignore", "_headers", "*/_headers"],
        Syntax { line: Some("#"), blocks: &[], quotes: "", chars: false, one_line_quotes: false },
    ),
    (
        &["*.jsonc", ".devcontainer/devcontainer.json", ".vscode/*.json", "*/.vscode/*.json"],
        Syntax { line: Some("//"), blocks: C_BLOCK, quotes: "\"", chars: false, one_line_quotes: false },
    ),
    (&["*.tex"], Syntax { line: Some("%"), blocks: &[], quotes: "", chars: false, one_line_quotes: false }),
];

pub(super) const TS_LANGUAGES: &[(&[&str], &str)] = &[
    (&["*.rs"], "rust"),
    (&["*.c", "*.h"], "c"),
    (&["*.hpp", "*.cpp", "*.cc", "*.cxx", "*.hh", "*.hxx"], "cpp"),
    (&["*.go"], "go"),
    (&["*.js", "*.mjs", "*.cjs", "*.jsx"], "javascript"),
    (&["*.ts", "*.mts", "*.cts"], "typescript"),
    (&["*.tsx"], "tsx"),
    (&["*.java"], "java"),
    (&["*.kt", "*.kts"], "kotlin"),
    (&["*.cs"], "csharp"),
    (&["*.swift"], "swift"),
    (&["*.scala"], "scala"),
    (&["*.dart"], "dart"),
    (&["*.zig"], "zig"),
    (&["*.sh", "*.bash", "*.zsh"], "bash"),
    (&["*.rb"], "ruby"),
    (&["*.lua"], "lua"),
    (&["*.sql"], "sql"),
    (&["*.css"], "css"),
    (&["*.scss"], "scss"),
];

/// Returns the tree-sitter language name for supported source paths.
pub(crate) fn ts_language_of(path: &str) -> Option<&'static str> {
    let name = Path::new(path).file_name().and_then(|s| s.to_str()).unwrap_or(path);
    for &(patterns, lang) in TS_LANGUAGES {
        if patterns.iter().any(|pat| fnmatchcase(name, pat) || fnmatchcase(path, pat)) {
            return Some(lang);
        }
    }
    None
}

/// Returns the fallback `Syntax` for `path` when `SYNTAXES` matches.
pub(super) fn syntax_of(path: &str) -> Option<&'static Syntax> {
    for (patterns, syntax) in SYNTAXES {
        if patterns.iter().any(|pat| fnmatchcase(path, pat)) {
            return Some(syntax);
        }
    }
    None
}

/// Returns `python` for Python files or the tree-sitter language name for supported paths.
pub(crate) fn language_of(path: &str) -> Option<&'static str> {
    if path.strip_suffix(".py").is_some() { Some("python") } else { ts_language_of(path) }
}

/// Reports whether Tersely extracts comments for `path`.
pub(crate) fn readable(path: &str) -> bool {
    path.strip_suffix(".py").is_some() || ts_language_of(path).is_some() || syntax_of(path).is_some()
}

fn build_comment_query(language: &Language) -> Option<Query> {
    let mut patterns = BTreeSet::new();
    for index in 0..language.node_kind_count() {
        let Ok(id) = u16::try_from(index) else {
            break;
        };
        if !language.node_kind_is_visible(id) {
            continue;
        }
        if let Some(kind) = language.node_kind_for_id(id)
            && kind.contains("comment")
        {
            let node =
                if language.node_kind_is_named(id) { format!("({kind})") } else { serde_json::to_string(kind).ok()? };
            patterns.insert(format!("{node} @comment"));
        }
    }
    if patterns.is_empty() {
        return None;
    }
    let source = patterns.into_iter().collect::<Vec<_>>().join("\n");
    Query::new(language, &source).ok()
}

pub(crate) fn python_language() -> &'static Language {
    static LANG: OnceLock<Language> = OnceLock::new();
    LANG.get_or_init(|| tree_sitter_python::LANGUAGE.into())
}

pub(super) fn python_comment_query() -> Option<&'static Query> {
    static QUERY: OnceLock<Option<Query>> = OnceLock::new();
    QUERY.get_or_init(|| build_comment_query(python_language())).as_ref()
}

pub(super) struct TsEntry {
    pub(super) language: Language,
    pub(super) query: Option<Query>,
}

pub(super) fn ts_entry_of(lang: &str) -> Option<&'static TsEntry> {
    macro_rules! cached_lang {
        ($init:expr) => {{
            static ENTRY: OnceLock<TsEntry> = OnceLock::new();
            Some(ENTRY.get_or_init(|| {
                let language: Language = $init;
                let query = build_comment_query(&language);
                TsEntry { language, query }
            }))
        }};
    }
    match lang {
        "rust" => cached_lang!(tree_sitter_rust::LANGUAGE.into()),
        "c" => cached_lang!(tree_sitter_c::LANGUAGE.into()),
        "cpp" => cached_lang!(tree_sitter_cpp::LANGUAGE.into()),
        "go" => cached_lang!(tree_sitter_go::LANGUAGE.into()),
        "javascript" => cached_lang!(tree_sitter_javascript::LANGUAGE.into()),
        "typescript" => cached_lang!(tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into()),
        "tsx" => cached_lang!(tree_sitter_typescript::LANGUAGE_TSX.into()),
        "java" => cached_lang!(tree_sitter_java::LANGUAGE.into()),
        "kotlin" => cached_lang!(tree_sitter_kotlin_ng::LANGUAGE.into()),
        "csharp" => cached_lang!(tree_sitter_c_sharp::LANGUAGE.into()),
        "swift" => cached_lang!(tree_sitter_swift::LANGUAGE.into()),
        "scala" => cached_lang!(tree_sitter_scala::LANGUAGE.into()),
        "dart" => cached_lang!(tree_sitter_dart::LANGUAGE.into()),
        "zig" => cached_lang!(tree_sitter_zig::LANGUAGE.into()),
        "bash" => cached_lang!(tree_sitter_bash::LANGUAGE.into()),
        "ruby" => cached_lang!(tree_sitter_ruby::LANGUAGE.into()),
        "lua" => cached_lang!(tree_sitter_lua::LANGUAGE.into()),
        "sql" => cached_lang!(tree_sitter_sequel::LANGUAGE.into()),
        "css" => cached_lang!(tree_sitter_css::LANGUAGE.into()),
        "scss" => cached_lang!(tree_sitter_scss::language()),
        _ => None,
    }
}

/// Returns the tree-sitter grammar for `lang` when supported.
pub(crate) fn ts_language_for(lang: &str) -> Option<Language> {
    ts_entry_of(lang).map(|entry| entry.language.clone())
}
