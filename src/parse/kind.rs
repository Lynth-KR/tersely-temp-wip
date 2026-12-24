// SPDX-License-Identifier: MIT
//! This module defines the kind of a file, which is the way the parse layer reads it.
//! The project layer determines the kind of each file once, and the layers above use that kind.

use super::language::{FIRST_COLUMN_HASH, INDENTED_HASH, JSONC, Language, ScannerSyntax};
use crate::text::glob::matches_glob;

/// This enum says how the parse layer reads a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Reading {
    /// A grammar, or a reader of its own, extracts the comments of the language.
    Code(Language),
    /// The markers of its comments alone find the comments, because no grammar reads the file.
    Scanned(&'static ScannerSyntax),
    Markdown,
    /// The file is a reStructuredText document.
    Rst,
}

/// This struct is the kind of a file that Tersely reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FileKind {
    /// This is the identifier of the language in VS Code, such as `cpp` or `typescriptreact`.
    pub(crate) id: &'static str,
    pub(crate) reading: Reading,
}

struct KindEntry {
    kind: FileKind,
    /// A path whose name ends with one of these matches, such as `.rs` or `CMakeLists.txt`.
    suffixes: &'static [&'static str],
    /// A path matches if one of these globs, such as `.gitignore` or `.vscode/*.json`, matches it in any folder.
    globs: &'static [&'static str],
}

const fn kind_entry(id: &'static str, reading: Reading, suffixes: &'static [&'static str]) -> KindEntry {
    KindEntry { kind: FileKind { id, reading }, suffixes, globs: &[] }
}

const fn code_entry(id: &'static str, language: Language, suffixes: &'static [&'static str]) -> KindEntry {
    kind_entry(id, Reading::Code(language), suffixes)
}

const fn scanned_entry(id: &'static str, syntax: &'static ScannerSyntax, globs: &'static [&'static str]) -> KindEntry {
    KindEntry { kind: FileKind { id, reading: Reading::Scanned(syntax) }, suffixes: &[], globs }
}

/// These are the kinds of files that Tersely reads, each with the identifier of its language in VS Code.
/// A language that VS Code does not include has the identifier of its most-installed extension, such as `kotlin`.
/// The first entry that matches a path decides, so the documents appear first, then the code, then the scanned files.
/// An identifier can name two entries that read their files in two ways, such as `shellscript` for Bash and zsh.
/// VS Code reads `_headers` of Netlify as plain text, so its entry has the identifier `plaintext`.
static KINDS: &[KindEntry] = &[
    kind_entry("markdown", Reading::Markdown, &[".md", ".markdown"]),
    kind_entry("restructuredtext", Reading::Rst, &[".rst"]),
    code_entry("rust", Language::Rust, &[".rs"]),
    code_entry("c", Language::C, &[".c", ".h"]),
    // A `.tpp` file contains the definitions of templates by convention, and VS Code 1.151.0 reads it as C++.
    // Vim v9.2.1531 assigns it no filetype, so its name decides here.
    code_entry(
        "cpp",
        Language::Cpp,
        &[
            ".hpp", ".cpp", ".cc", ".cxx", ".hh", ".hxx", ".C", ".H", ".c++", ".ipp", ".moc", ".tcc", ".inl", ".ixx",
            ".mpp", ".cppm", ".ccm", ".cxxm", ".c++m", ".tlh", ".tpp",
        ],
    ),
    code_entry("objective-c", Language::ObjectiveC, &[".m"]),
    // No tree-sitter grammar reads Objective-C++.
    // The grammar of C++ reads the `//` in a string such as `@"https://a.b"` as a comment.
    // The grammar of Objective-C does not.
    code_entry("objective-cpp", Language::ObjectiveC, &[".mm"]),
    code_entry("go", Language::Go, &[".go"]),
    code_entry("javascript", Language::JavaScript, &[".js", ".mjs", ".cjs"]),
    code_entry("javascriptreact", Language::JavaScript, &[".jsx"]),
    code_entry("typescript", Language::TypeScript, &[".ts", ".mts", ".cts"]),
    code_entry("typescriptreact", Language::Tsx, &[".tsx"]),
    code_entry("java", Language::Java, &[".java"]),
    code_entry("kotlin", Language::Kotlin, &[".kt", ".kts"]),
    code_entry("csharp", Language::CSharp, &[".cs"]),
    code_entry("swift", Language::Swift, &[".swift"]),
    code_entry("scala", Language::Scala, &[".scala"]),
    code_entry("dart", Language::Dart, &[".dart"]),
    code_entry("zig", Language::Zig, &[".zig"]),
    code_entry("shellscript", Language::Bash, &[".sh", ".bash"]),
    // The grammar of Bash reads the glob qualifiers and the parameter flags of zsh as errors, and omits comments there.
    code_entry("shellscript", Language::Zsh, &[".zsh"]),
    code_entry("julia", Language::Julia, &[".jl"]),
    code_entry("cmake", Language::CMake, &["CMakeLists.txt", ".cmake"]),
    code_entry("dockerfile", Language::Dockerfile, &["Dockerfile", "Containerfile"]),
    code_entry("powershell", Language::PowerShell, &[".ps1", ".psm1", ".psd1"]),
    // The configuration files of clang-format, clang-tidy and clangd are YAML.
    code_entry("yaml", Language::Yaml, &[".yml", ".yaml", ".clang-format", ".clang-tidy", ".clangd"]),
    code_entry("toml", Language::Toml, &[".toml"]),
    code_entry("ruby", Language::Ruby, &[".rb"]),
    code_entry("lua", Language::Lua, &[".lua"]),
    code_entry("php", Language::Php, &[".php"]),
    code_entry("sql", Language::Sql, &[".sql"]),
    code_entry("css", Language::Css, &[".css"]),
    code_entry("scss", Language::Scss, &[".scss"]),
    code_entry("python", Language::Python, &[".py"]),
    code_entry("svelte", Language::Svelte, &[".svelte"]),
    scanned_entry("ignore", &FIRST_COLUMN_HASH, &[".gitignore", ".dockerignore", "*.prettierignore"]),
    scanned_entry("ignore", &INDENTED_HASH, &["*.vscodeignore"]),
    scanned_entry("plaintext", &INDENTED_HASH, &["_headers"]),
    scanned_entry("jsonc", &JSONC, &["*.jsonc", ".devcontainer/devcontainer.json", ".vscode/*.json"]),
];

/// Reports whether `pattern` matches `path` or the rest of `path` after any `/`, so a file kind matches in any folder.
fn matches_in_any_folder(path: &str, pattern: &str) -> bool {
    matches_glob(path, pattern)
        || path.match_indices('/').any(|(slash_offset, _)| matches_glob(&path[slash_offset + 1..], pattern))
}

fn entry_matches_path(entry: &KindEntry, path: &str) -> bool {
    entry.suffixes.iter().any(|suffix| path.ends_with(suffix))
        || entry.globs.iter().any(|glob| matches_in_any_folder(path, glob))
}

impl FileKind {
    /// Returns the kind that the name of `path` determines, such as its extension.
    /// It returns `None` for a file that Tersely does not read.
    #[must_use]
    pub(crate) fn from_name(path: &str) -> Option<Self> {
        KINDS.iter().find(|entry| entry_matches_path(entry, path)).map(|entry| entry.kind)
    }

    /// Returns the first kind of `KINDS` with the identifier `id`, such as the kind of a part of a component of Svelte.
    #[must_use]
    pub(crate) fn with_id(id: &str) -> Option<Self> {
        KINDS.iter().find(|entry| entry.kind.id == id).map(|entry| entry.kind)
    }

    /// Returns the kind for identifier `id` on `path`, inspecting `first_line` when needed.
    /// Because Visual Studio Code maps both Bash and Zsh to `shellscript`, paths or shebangs naming `zsh` select Zsh.
    /// When neither names `zsh`, `shellscript` defaults to Bash.
    /// Other identifiers with multiple entries select an entry that matches `path`, or otherwise the first entry.
    /// When Tersely does not read `id`, this returns `None`.
    pub(crate) fn for_id(id: &str, path: &str, first_line: impl FnOnce() -> Option<String>) -> Option<Self> {
        if id == "shellscript" {
            let is_zsh_entry =
                |entry: &&KindEntry| entry.kind.id == id && entry.kind.reading == Reading::Code(Language::Zsh);
            let is_zsh = KINDS.iter().filter(is_zsh_entry).any(|entry| entry_matches_path(entry, path))
                || first_line().is_some_and(|line| shebang_extension(&line) == Some("zsh"));
            if is_zsh {
                return KINDS.iter().find(is_zsh_entry).map(|entry| entry.kind);
            }
            return Self::with_id(id);
        }
        KINDS
            .iter()
            .find(|entry| entry.kind.id == id && entry_matches_path(entry, path))
            .or_else(|| KINDS.iter().find(|entry| entry.kind.id == id))
            .map(|entry| entry.kind)
    }

    /// Returns the language of a file of source code.
    #[must_use]
    pub(crate) fn language(self) -> Option<Language> {
        match self.reading {
            Reading::Code(language) => Some(language),
            Reading::Scanned(_) | Reading::Markdown | Reading::Rst => None,
        }
    }

    #[cfg(test)]
    pub(crate) fn all() -> impl Iterator<Item = Self> {
        KINDS.iter().map(|entry| entry.kind)
    }

    /// Reports whether the parse layer reads the file whole, as Markdown or as reStructuredText.
    #[must_use]
    pub(crate) fn is_document(self) -> bool {
        matches!(self.reading, Reading::Markdown | Reading::Rst)
    }
}

/// Returns each non-document language identifier in `KINDS`, once and in order.
pub(crate) fn comment_language_ids() -> impl Iterator<Item = &'static str> {
    KINDS.iter().enumerate().filter_map(|(index, entry)| {
        (!entry.kind.is_document() && !KINDS[..index].iter().any(|previous| previous.kind.id == entry.kind.id))
            .then_some(entry.kind.id)
    })
}

/// Returns the extension of the language of the program that the shebang `line` runs.
/// It returns `None` for a program of a language that Tersely does not read, and for a line that is not a shebang.
/// The result ignores the directory of the program, because each system installs it elsewhere.
/// The kernel of Linux runs the first word after `#!` (`fs/binfmt_script.c`).
/// `env` runs the first word that is neither an option nor an assignment (GNU coreutils `env`).
/// Its options `-u` and `-C` consume the next word, and so does `-P` of the `env` of the BSDs.
#[must_use]
pub(crate) fn shebang_extension(line: &str) -> Option<&'static str> {
    fn program_basename(word: &str) -> &str {
        word.rsplit('/').next().unwrap_or(word)
    }
    let mut words = line.strip_prefix("#!")?.split_whitespace();
    let mut program = program_basename(words.next()?);
    if program == "env" {
        program = loop {
            let word = words.next()?;
            if ["-u", "-C", "-P", "--unset", "--chdir"].contains(&word) {
                words.next();
            } else if !word.starts_with('-') && !word.contains('=') {
                break program_basename(word);
            }
        };
    }
    // A version can follow the name, as in `python3.13` or `lua5.4`.
    let program_stem = program.trim_end_matches(|ch: char| ch.is_ascii_digit() || ch == '.');
    match program_stem {
        "sh" | "bash" | "dash" | "ksh" | "ash" | "mksh" => Some("sh"),
        "zsh" => Some("zsh"),
        "python" => Some("py"),
        "ruby" => Some("rb"),
        "node" | "nodejs" => Some("js"),
        "lua" | "luajit" => Some("lua"),
        "pwsh" | "powershell" => Some("ps1"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_name_resolves_documents_languages_and_scanned_files() {
        assert_eq!(FileKind::from_name("a.md").map(|kind| kind.reading), Some(Reading::Markdown));
        assert_eq!(FileKind::from_name("a.rst").map(|kind| kind.reading), Some(Reading::Rst));
        assert_eq!(FileKind::from_name("a.rs").and_then(FileKind::language), Some(Language::Rust));
        assert!(matches!(FileKind::from_name(".gitignore").map(|kind| kind.reading), Some(Reading::Scanned(_))));
        assert_eq!(FileKind::from_name("package.json"), None);
    }

    #[test]
    fn for_id_selects_the_entry_for_shellscript_and_ignore() {
        let bash = FileKind::for_id("shellscript", "run.sh", || None);
        assert_eq!(bash.and_then(FileKind::language), Some(Language::Bash));
        let zsh_by_extension = FileKind::for_id("shellscript", "run.zsh", || None);
        assert_eq!(zsh_by_extension.and_then(FileKind::language), Some(Language::Zsh));
        let zsh_by_shebang = FileKind::for_id("shellscript", "bin/run", || Some("#!/usr/bin/env zsh".to_string()));
        assert_eq!(zsh_by_shebang.and_then(FileKind::language), Some(Language::Zsh));
        let bash_fallback = FileKind::for_id("shellscript", "bin/run", || Some("#!/bin/bash".to_string()));
        assert_eq!(bash_fallback.and_then(FileKind::language), Some(Language::Bash));

        assert_eq!(
            FileKind::for_id("ignore", "sub/app.vscodeignore", || None),
            FileKind::from_name("app.vscodeignore")
        );
        assert_eq!(FileKind::for_id("ignore", "custom.ignore", || None), FileKind::with_id("ignore"));
        assert_eq!(FileKind::for_id("unknown-id", "a.txt", || None), None);
    }
}
