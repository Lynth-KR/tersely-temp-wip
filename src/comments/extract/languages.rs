// SPDX-License-Identifier: MIT
//! Defines supported programming languages, Tree-sitter grammar caches, and fallback lexer specs.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::OnceLock;

use tree_sitter::{Language as TsLanguage, Query};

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
        &[".gitignore", ".dockerignore", "*.prettierignore", "*.vscodeignore", "_headers"],
        Syntax { line: Some("#"), blocks: &[], quotes: "", chars: false, one_line_quotes: false },
    ),
    (
        &["*.jsonc", ".devcontainer/devcontainer.json", ".vscode/*.json"],
        Syntax { line: Some("//"), blocks: C_BLOCK, quotes: "\"", chars: false, one_line_quotes: false },
    ),
    (&["*.tex"], Syntax { line: Some("%"), blocks: &[], quotes: "", chars: false, one_line_quotes: false }),
];

/// A programming language whose comments Tersely reads through a tree-sitter grammar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Language {
    Rust,
    C,
    Cpp,
    Go,
    JavaScript,
    TypeScript,
    Tsx,
    Java,
    Kotlin,
    CSharp,
    Swift,
    Scala,
    Dart,
    Zig,
    Bash,
    Ruby,
    Lua,
    Sql,
    Css,
    Scss,
    Python,
}

pub(super) const TS_LANGUAGES: &[(&[&str], Language)] = &[
    (&["*.rs"], Language::Rust),
    (&["*.c", "*.h"], Language::C),
    (&["*.hpp", "*.cpp", "*.cc", "*.cxx", "*.hh", "*.hxx"], Language::Cpp),
    (&["*.go"], Language::Go),
    (&["*.js", "*.mjs", "*.cjs", "*.jsx"], Language::JavaScript),
    (&["*.ts", "*.mts", "*.cts"], Language::TypeScript),
    (&["*.tsx"], Language::Tsx),
    (&["*.java"], Language::Java),
    (&["*.kt", "*.kts"], Language::Kotlin),
    (&["*.cs"], Language::CSharp),
    (&["*.swift"], Language::Swift),
    (&["*.scala"], Language::Scala),
    (&["*.dart"], Language::Dart),
    (&["*.zig"], Language::Zig),
    (&["*.sh", "*.bash", "*.zsh"], Language::Bash),
    (&["*.rb"], Language::Ruby),
    (&["*.lua"], Language::Lua),
    (&["*.sql"], Language::Sql),
    (&["*.css"], Language::Css),
    (&["*.scss"], Language::Scss),
    (&["*.py"], Language::Python),
];

/// Returns the language of a supported source path.
pub(crate) fn language_of(path: &str) -> Option<Language> {
    let name = Path::new(path).file_name().and_then(|s| s.to_str()).unwrap_or(path);
    for &(patterns, lang) in TS_LANGUAGES {
        if patterns.iter().any(|pat| fnmatchcase(name, pat) || fnmatchcase(path, pat)) {
            return Some(lang);
        }
    }
    None
}

/// Reports whether `pat` matches `path` or the part of `path` after a `/`, so a file kind matches in any folder.
fn matches_in_any_folder(path: &str, pat: &str) -> bool {
    fnmatchcase(path, pat) || path.match_indices('/').any(|(slash, _)| fnmatchcase(&path[slash + 1..], pat))
}

/// Returns the fallback `Syntax` for `path` when `SYNTAXES` matches.
pub(super) fn syntax_of(path: &str) -> Option<&'static Syntax> {
    for (patterns, syntax) in SYNTAXES {
        if patterns.iter().any(|pat| matches_in_any_folder(path, pat)) {
            return Some(syntax);
        }
    }
    None
}

/// Reports whether Tersely extracts comments for `path`.
pub(crate) fn readable(path: &str) -> bool {
    language_of(path).is_some() || syntax_of(path).is_some()
}

fn build_comment_query(language: &TsLanguage) -> Option<Query> {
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

pub(super) struct TsEntry {
    pub(super) language: TsLanguage,
    pub(super) query: Option<Query>,
}

pub(super) fn ts_entry_of(lang: Language) -> &'static TsEntry {
    macro_rules! cached_lang {
        ($init:expr) => {{
            static ENTRY: OnceLock<TsEntry> = OnceLock::new();
            ENTRY.get_or_init(|| {
                let language: TsLanguage = $init;
                let query = build_comment_query(&language);
                TsEntry { language, query }
            })
        }};
    }
    match lang {
        Language::Rust => cached_lang!(tree_sitter_rust::LANGUAGE.into()),
        Language::C => cached_lang!(tree_sitter_c::LANGUAGE.into()),
        Language::Cpp => cached_lang!(tree_sitter_cpp::LANGUAGE.into()),
        Language::Go => cached_lang!(tree_sitter_go::LANGUAGE.into()),
        Language::JavaScript => cached_lang!(tree_sitter_javascript::LANGUAGE.into()),
        Language::TypeScript => cached_lang!(tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into()),
        Language::Tsx => cached_lang!(tree_sitter_typescript::LANGUAGE_TSX.into()),
        Language::Java => cached_lang!(tree_sitter_java::LANGUAGE.into()),
        Language::Kotlin => cached_lang!(tree_sitter_kotlin_ng::LANGUAGE.into()),
        Language::CSharp => cached_lang!(tree_sitter_c_sharp::LANGUAGE.into()),
        Language::Swift => cached_lang!(tree_sitter_swift::LANGUAGE.into()),
        Language::Scala => cached_lang!(tree_sitter_scala::LANGUAGE.into()),
        Language::Dart => cached_lang!(tree_sitter_dart::LANGUAGE.into()),
        Language::Zig => cached_lang!(tree_sitter_zig::LANGUAGE.into()),
        Language::Bash => cached_lang!(tree_sitter_bash::LANGUAGE.into()),
        Language::Ruby => cached_lang!(tree_sitter_ruby::LANGUAGE.into()),
        Language::Lua => cached_lang!(tree_sitter_lua::LANGUAGE.into()),
        Language::Sql => cached_lang!(tree_sitter_sequel::LANGUAGE.into()),
        Language::Css => cached_lang!(tree_sitter_css::LANGUAGE.into()),
        Language::Scss => cached_lang!(tree_sitter_scss::language()),
        Language::Python => cached_lang!(tree_sitter_python::LANGUAGE.into()),
    }
}

/// Returns the tree-sitter grammar for `lang`.
pub(crate) fn ts_language_for(lang: Language) -> &'static TsLanguage {
    &ts_entry_of(lang).language
}
