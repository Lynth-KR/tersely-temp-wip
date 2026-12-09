// SPDX-License-Identifier: MIT
//! This module extracts line comments, block comments, and Python docstrings from source files.

mod delimiters;
mod languages;
mod scanner;
mod treesitter;

use std::collections::BTreeMap;

use languages::syntax_of;
use scanner::scan;
use treesitter::{python_comments, treesitter_comments};

pub(crate) use languages::ts_language_for;
pub use languages::{Language, language_of, readable};
pub(crate) use treesitter::{first_non_extra_named_child, is_comment_node, python_docstring_statements};

/// Python docstring lines carry this marker.
pub const DOCSTRING: &str = "\"\"\"";

// THE IMPLEMENTATION BELOW IS NON-OBVIOUS AND NEEDS A COMMENT EXPLAINING THE RATIONALE.
pub(super) const BANNER_RUN: usize = 5;

/// These are the markers that open a block comment or a block of text, which a line of it does not start with.
const BLOCK_MARKERS: &[&str] = &["\"\"\"", "/*", "/**", "/*!", "--[[", "<!--"];

/// Reports whether `marker` opens a block comment of the C syntax, in any language that uses it.
#[must_use]
pub fn is_c_block(marker: &str) -> bool {
    matches!(marker, "/*" | "/**" | "/*!")
}

/// This is one comment line that extraction found, with its marker and source placement.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Comment {
    pub text: String,
    pub marker: String,
    pub code: bool,
    /// This is the byte offset in the source line where the comment starts, when code comes before it.
    pub after_code: Option<usize>,
}

impl Comment {
    /// Reports whether the comment is a line of a block comment of the C syntax.
    #[must_use]
    pub fn is_c_block(&self) -> bool {
        is_c_block(&self.marker)
    }

    /// Reports whether the comment is a line of a Python docstring.
    #[must_use]
    pub fn is_docstring(&self) -> bool {
        self.marker == DOCSTRING
    }

    /// Reports whether the comment is a line of a block, so its text does not start with its marker.
    pub(crate) fn is_block(&self) -> bool {
        BLOCK_MARKERS.contains(&self.marker.as_str())
    }

    /// Builds the comment of a `tersely:` directive in an HTML comment of Markdown.
    pub(crate) fn directive(text: &str) -> Self {
        Self { text: text.to_string(), marker: "<!--".to_string(), code: false, after_code: None }
    }
}

/// Groups the comment lines at consecutive line numbers into runs.
/// `joins(first, (number, previous), comment)` tells whether `comment` continues a run.
/// It gets the first comment of the run, and the line number and the comment of its last line.
pub(crate) fn group_runs(
    comments: &BTreeMap<usize, Comment>,
    joins: impl Fn(&Comment, (usize, &Comment), &Comment) -> bool,
) -> Vec<Vec<usize>> {
    let mut found: Vec<Vec<usize>> = Vec::new();
    for (&number, comment) in comments {
        if let Some(run) = found.last_mut()
            && let Some(&last) = run.last()
            && last + 1 == number
            && joins(&comments[&run[0]], (last, &comments[&last]), comment)
        {
            run.push(number);
        } else {
            found.push(vec![number]);
        }
    }
    found
}

/// Returns true when the entire text matches a decorative banner line.
pub(crate) fn is_banner(text: &str) -> bool {
    let bytes = text.trim().as_bytes();
    if bytes.len() < BANNER_RUN {
        return false;
    }
    let first = bytes[0];
    if matches!(first, b'=' | b'-' | b'*' | b'#' | b'/' | b'~' | b'_' | b'+') && bytes.iter().all(|&b| b == first) {
        return true;
    }
    bytes.len() >= 6
        && !bytes.contains(&b'\n')
        // A titled banner takes no `/`, so `/// Section ///` stays a doc comment.
        && matches!(first, b'=' | b'-' | b'*' | b'#' | b'~' | b'_' | b'+')
        && bytes[1] == first
        && bytes[2] == first
        && bytes[bytes.len() - 3..].iter().all(|&b| b == first)
}

/// Extracts all comments from `text` according to `path`, returning `None` for unsupported paths.
#[must_use]
pub fn comments_of(path: &str, text: &str) -> Option<BTreeMap<usize, Comment>> {
    let mut found = match language_of(path) {
        Some(Language::Python) => python_comments(text),
        Some(lang) => treesitter_comments(text, lang),
        None => scan(text, syntax_of(path)?),
    };
    if text.starts_with("#!") {
        found.remove(&1);
    }
    Some(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use delimiters::{doc_block_marker, split_line_comment};
    use languages::TS_LANGUAGES;

    #[test]
    fn language_detection_matches_step_one_extensions() {
        assert_eq!(language_of("src/main.rs"), Some(Language::Rust));
        assert_eq!(language_of("src/main.c"), Some(Language::C));
        assert_eq!(language_of("include/api.h"), Some(Language::C));
        assert_eq!(language_of("src/main.cpp"), Some(Language::Cpp));
        assert_eq!(language_of("include/api.hpp"), Some(Language::Cpp));
        assert_eq!(language_of("a.cc"), Some(Language::Cpp));
        assert_eq!(language_of("a.cxx"), Some(Language::Cpp));
        assert_eq!(language_of("a.hh"), Some(Language::Cpp));
        assert_eq!(language_of("a.hxx"), Some(Language::Cpp));
        assert_eq!(language_of("main.go"), Some(Language::Go));
        assert_eq!(language_of("app.jsx"), Some(Language::JavaScript));
        assert_eq!(language_of("mod.mts"), Some(Language::TypeScript));
        assert_eq!(language_of("view.tsx"), Some(Language::Tsx));
        assert_eq!(language_of("Main.java"), Some(Language::Java));
        assert_eq!(language_of("build.kts"), Some(Language::Kotlin));
        assert_eq!(language_of("Program.cs"), Some(Language::CSharp));
        assert_eq!(language_of("App.swift"), Some(Language::Swift));
        assert_eq!(language_of("App.scala"), Some(Language::Scala));
        assert_eq!(language_of("main.dart"), Some(Language::Dart));
        assert_eq!(language_of("main.zig"), Some(Language::Zig));
        assert_eq!(language_of("run.zsh"), Some(Language::Bash));
        assert_eq!(language_of("app.rb"), Some(Language::Ruby));
        assert_eq!(language_of("init.lua"), Some(Language::Lua));
        assert_eq!(language_of("query.sql"), Some(Language::Sql));
        assert_eq!(language_of("site.css"), Some(Language::Css));
        assert_eq!(language_of("site.scss"), Some(Language::Scss));
        assert_eq!(language_of("a.py"), Some(Language::Python));
        assert_eq!(language_of("a.c"), Some(Language::C));
        assert_eq!(language_of("a.rs"), Some(Language::Rust));
        assert!(readable("a.py"));
        assert!(readable("a.c"));
        assert!(readable("a.hpp"));
        assert!(readable("a.rs"));
        assert!(readable("a.toml"));
        assert!(readable(".gitignore"));
        assert!(!readable("README.md"));
    }

    #[test]
    fn a_file_kind_with_a_fixed_name_matches_in_any_folder() {
        for name in [
            ".gitignore",
            ".dockerignore",
            ".clang-format",
            ".clangd",
            "_headers",
            ".vscode/settings.json",
            ".devcontainer/devcontainer.json",
        ] {
            assert!(readable(name), "{name} at the root");
            let nested = format!("sub/dir/{name}");
            assert!(readable(&nested), "{nested}");
        }
    }

    #[test]
    fn extracts_rust_doc_comments_and_nested_blocks() -> Result<(), Box<dyn std::error::Error>> {
        let src = concat!(
            "//! Crate doc.\n",
            "/// Outer doc.\n",
            "fn f() {\n",
            "    /* outer /* inner */ end */\n",
            "    let ch = '\"'; // Note.\n",
            "}\n",
        );
        let found = comments_of("lib.rs", src).ok_or("missing Rust comments")?;
        assert_eq!(found[&1].marker, "//!");
        assert_eq!(found[&1].text, "Crate doc.");
        assert_eq!(found[&2].marker, "///");
        assert_eq!(found[&2].text, "Outer doc.");
        assert_eq!(found[&4].marker, "/*");
        assert_eq!(found[&4].text, "outer /* inner */ end");
        assert!(found[&5].after_code.is_some());
        assert_eq!(found[&5].text, "Note.");
        Ok(())
    }

    #[test]
    fn skips_go_cgo_preamble_comments() -> Result<(), Box<dyn std::error::Error>> {
        let src = concat!(
            "// Package doc stays.\n\n",
            "// #include <stdlib.h>\n",
            "/* static int v = 1; */\n",
            "import \"C\"\n\n",
            "import (\n",
            "    \"fmt\"\n",
            "    // #define FOO 1\n",
            "    \"C\"\n",
            ")\n\n",
            "// Normal Go comment.\n",
            "func main() {}\n",
        );
        let found = comments_of("main.go", src).ok_or("missing Go comments")?;
        assert_eq!(found[&1].text, "Package doc stays.");
        assert!(!found.contains_key(&3));
        assert!(!found.contains_key(&4));
        assert!(!found.contains_key(&9));
        assert_eq!(found[&13].text, "Normal Go comment.");
        Ok(())
    }

    #[test]
    fn scans_fallback_syntaxes_with_quotes_chars_and_unicode_columns() -> Result<(), Box<dyn std::error::Error>> {
        let toml = "key = \"# not a comment\" # Comment.\n";
        let toml_found = comments_of("Cargo.toml", toml).ok_or("missing TOML comments")?;
        assert_eq!(toml_found[&1].after_code, Some(24));
        assert_eq!(toml_found[&1].text, "Comment.");

        let tex = "100\\% real\n% Tex comment.\n";
        let tex_found = comments_of("doc.tex", tex).ok_or("missing TeX comments")?;
        assert!(!tex_found.contains_key(&1));
        assert_eq!(tex_found[&2].marker, "%");
        assert_eq!(tex_found[&2].text, "Tex comment.");

        let svelte = "<script>\nconst s = \"café\"; // Label.\n</script>\n<!-- Html note. -->\n";
        let svelte_found = comments_of("App.svelte", svelte).ok_or("missing Svelte comments")?;
        assert_eq!(svelte_found[&2].after_code, Some(19));
        assert_eq!(svelte_found[&2].text, "Label.");
        assert_eq!(svelte_found[&4].marker, "<!--");
        assert_eq!(svelte_found[&4].text, "Html note.");

        Ok(())
    }

    #[test]
    fn split_line_comment_handles_runs_doc_markers_and_banners() {
        assert_eq!(split_line_comment("## Text.", "#"), ("##", "Text."));
        assert_eq!(split_line_comment("##", "#"), ("##", ""));
        assert_eq!(split_line_comment("###", "#"), ("###", ""));
        assert_eq!(split_line_comment("#####", "#"), ("#", "####"));
        assert_eq!(split_line_comment("/// Text.", "//"), ("///", "Text."));
        assert_eq!(split_line_comment("//! Text.", "//"), ("//!", "Text."));
        assert_eq!(split_line_comment("//// Text.", "//"), ("////", "Text."));
        assert_eq!(split_line_comment("////////////////", "//"), ("///", "/////////////"));
    }

    #[test]
    fn extracts_cpp_line_continuation_and_block_doc_comments() -> Result<(), Box<dyn std::error::Error>> {
        let source = "// Run it as\n//   blaze run \\\n//     examples/cpp/a \\\n  -- --mode latex\nint x;\n";
        let found = comments_of("a.cpp", source).ok_or("missing C++ comments")?;
        let texts: Vec<(usize, &str)> = found.iter().map(|(&n, c)| (n, c.text.as_str())).collect();
        assert_eq!(
            texts,
            vec![(1, "Run it as"), (2, "  blaze run \\"), (3, "    examples/cpp/a \\"), (4, "  -- --mode latex"),]
        );

        let doc = comments_of("a.c", "/** Text. */\n/* *** */\n/* ***** */\n/*** Starred. ***/\n")
            .ok_or("missing C comments")?;
        assert_eq!(doc[&1].marker, "/**");
        assert_eq!(doc[&1].text, "Text.");
        assert_eq!(doc[&2].marker, "/*");
        assert!(!is_banner(&doc[&2].text));
        assert_eq!(doc[&3].marker, "/*");
        assert!(is_banner(&doc[&3].text));
        assert_eq!(doc[&4].marker, "/*");
        assert_eq!(doc[&4].text, "Starred.");
        Ok(())
    }

    #[test]
    fn extracts_python_docstrings_comments_and_pep723() -> Result<(), Box<dyn std::error::Error>> {
        let src = concat!(
            "#!/usr/bin/env python3\n",
            "# /// script\n",
            "# requires-python = '>=3.11'\n",
            "# ///\n",
            "\"\"\"Module doc.\"\"\"\n",
            "def f():\n",
            "    \"\"\"First line.\n\n    Indented.\n    \"\"\"\n",
            "    b\"\"\"Not a docstring.\"\"\"\n",
            "    f\"\"\"Not a docstring.\"\"\"\n",
            "    t\"\"\"Not a docstring.\"\"\"\n",
            "    x = 1  # Inline note.\n",
        );
        let found = comments_of("a.py", src).ok_or("missing python comments")?;
        assert!(!found.contains_key(&1));
        assert!(found[&2].code);
        assert!(found[&3].code);
        assert!(found[&4].code);
        assert_eq!(found[&5].marker, DOCSTRING);
        assert_eq!(found[&5].text, "Module doc.");
        assert_eq!(found[&7].text, "First line.");
        assert_eq!(found[&9].text, "Indented.");
        assert!(!found.contains_key(&11));
        assert!(!found.contains_key(&12));
        assert!(!found.contains_key(&13));
        assert_eq!(found[&14].after_code, Some(11));
        assert_eq!(found[&14].text, "Inline note.");
        Ok(())
    }

    #[test]
    fn python_syntax_error_and_unicode_columns() -> Result<(), Box<dyn std::error::Error>> {
        assert_eq!(comments_of("a.py", "def broken(:\n    # ok\n"), Some(BTreeMap::new()));
        let cpp = comments_of("a.cpp", "const char* s = \"café\"; // Note.\n").ok_or("missing C++ comments")?;
        assert_eq!(cpp[&1].after_code, Some(25));
        Ok(())
    }

    #[test]
    fn python_async_raw_concat_and_unclosed_metadata() -> Result<(), Box<dyn std::error::Error>> {
        let src = concat!(
            "# /// script\n",
            "# requires-python = '>=3.11'\n",
            "async def f():\n",
            "    # Comment before docstring.\n",
            "    r'''Raw doc.'''\n",
            "\n",
            "def g():\n",
            "    \"First \" \\\n",
            "    \"second.\"\n",
            "\n",
            "def h():\n",
            "    rb'''Bytes.'''\n",
            "    fr\"\"\"Formatted.\"\"\"\n",
        );
        let found = comments_of("a.py", src).ok_or("missing python comments")?;
        assert!(!found[&1].code);
        assert!(!found[&2].code);
        assert_eq!(found[&4].text, "Comment before docstring.");
        assert_eq!(found[&5].marker, DOCSTRING);
        assert_eq!(found[&5].text, "Raw doc.");
        assert_eq!(found[&8].marker, DOCSTRING);
        assert_eq!(found[&9].marker, DOCSTRING);
        assert!(!found.contains_key(&12));
        assert!(!found.contains_key(&13));
        Ok(())
    }

    #[test]
    fn banner_and_doc_block_helpers_match_regex_edge_cases() {
        assert!(is_banner("  =====  "));
        assert!(is_banner("/////"));
        assert!(is_banner("  *** Section Title ***  "));
        assert!(is_banner("~~~ 한국어 배너 ~~~"));
        assert!(!is_banner("/// Section ///"));
        assert!(!is_banner("---\n---"));
        assert!(!is_banner("****"));
        assert!(!is_banner("***x**"));

        assert_eq!(doc_block_marker("/** Doc */"), Some("*"));
        assert_eq!(doc_block_marker("/*! Doc */"), Some("!"));
        assert_eq!(doc_block_marker("/*** Banner ***/"), None);
        assert_eq!(doc_block_marker("/**/"), None);
        assert_eq!(doc_block_marker("/* Plain */"), None);
    }

    #[test]
    fn rust_nested_comments_are_read_once_in_source_order() -> Result<(), Box<dyn std::error::Error>> {
        let text = "/** Outer /* inner */ text. */ /* Later. */\nfn f() {}\n";
        let found = comments_of("a.rs", text).ok_or("missing Rust comments")?;
        assert_eq!(found.len(), 1);
        assert_eq!(found[&1].text, "Outer /* inner */ text. Later.");
        assert_eq!(found[&1].marker, "/**");
        Ok(())
    }

    #[test]
    fn the_cgo_preamble_is_code_and_no_comment() -> Result<(), Box<dyn std::error::Error>> {
        let text = concat!(
            "package foo\n\n// Package foo wraps x.\n\n",
            "// a\n/*\n#include <x.h>\nstatic int one(void) { return 1; }\n*/\nimport \"C\"\n\n",
            "import (\n\t// b\n\t\"C\"\n\t\"fmt\"\n)\n\n",
            "// c\nimport (\n\t\"C\"\n)\n\n",
            "// d\nimport (\n\t\"os\"\n\t\"C\"\n)\n",
        );
        let found = comments_of("a.go", text).ok_or("missing Go comments")?;
        let texts: Vec<&str> = found.values().map(|c| c.text.as_str()).collect();
        assert_eq!(texts, ["Package foo wraps x.", "d"]);
        Ok(())
    }

    #[test]
    fn a_lua_comment_marker_is_not_left_in_the_text() -> Result<(), Box<dyn std::error::Error>> {
        let cases = [
            ("-- a", "a"),
            ("--- a", "a"),
            ("---- a", "a"),
            ("---@param timeout number The time.", "@param timeout number The time."),
            ("--[[ a ]]", "a"),
            ("--[=[ a ]=]", "a"),
            ("--[==[ a ]==]", "a"),
        ];
        for (source, text) in cases {
            let found = comments_of("a.lua", &format!("{source}\n")).ok_or("missing Lua comments")?;
            let texts: Vec<&str> = found.values().map(|c| c.text.as_str()).collect();
            assert_eq!(texts, [text], "{source}");
        }
        Ok(())
    }

    #[test]
    fn the_whole_run_of_a_line_marker_is_not_left_in_the_text() -> Result<(), Box<dyn std::error::Error>> {
        let cases = [
            ("a.lua", "---- Text.", "----"),
            ("a.sql", "---- Text.", "----"),
            ("a.c", "//// Text.", "////"),
            ("a.go", "///// Text.", "/////"),
            ("a.rs", "//// Text.\nfn f() {}", "////"),
            ("a.hpp", "//// Text.", "////"),
            ("a.py", "## Text.", "##"),
            ("b.py", "### Text.", "###"),
            ("a.sh", "### Text.", "###"),
            ("a.rb", "## Text.", "##"),
            ("a.toml", "## Text.", "##"),
            ("a.yaml", "### Text.", "###"),
            ("a.jl", "## Text.", "##"),
            ("a.tex", "%% Text.", "%%"),
            ("a.c", "/*** Text. ***/", "/*"),
        ];
        for (name, source, marker) in cases {
            let found = comments_of(name, &format!("{source}\n")).ok_or("missing comments")?;
            let pairs: Vec<(&str, &str)> = found.values().map(|c| (c.marker.as_str(), c.text.as_str())).collect();
            assert_eq!(pairs, [(marker, "Text.")], "{name} {source}");
        }
        Ok(())
    }

    #[test]
    fn a_line_comment_that_a_backslash_continues_is_one_comment_on_each_line() -> Result<(), Box<dyn std::error::Error>>
    {
        let source = "// Run it as\n//   blaze run \\\n//     examples/cpp/a \\\n  -- --mode latex\nint x;\n";
        let found = comments_of("a.cpp", source).ok_or("missing C++ comments")?;
        let texts: Vec<(usize, &str)> = found.iter().map(|(&n, c)| (n, c.text.as_str())).collect();
        assert_eq!(
            texts,
            [(1, "Run it as"), (2, "  blaze run \\"), (3, "    examples/cpp/a \\"), (4, "  -- --mode latex")]
        );
        Ok(())
    }

    // A grammar whose ABI the tree-sitter of Tersely no longer takes fails here, in the commit that moves tree-sitter.
    #[test]
    fn each_grammar_loads_into_the_tree_sitter_of_tersely() -> Result<(), Box<dyn std::error::Error>> {
        let mut parser = tree_sitter::Parser::new();
        for &(_, lang) in TS_LANGUAGES {
            let entry = languages::ts_entry_of(lang);
            parser.set_language(&entry.language).map_err(|err| format!("{lang:?}: {err}"))?;
            assert!(entry.query.is_some(), "{lang:?} has no comment query");
        }
        Ok(())
    }

    #[test]
    fn comment_nodes_of_each_language_are_found() -> Result<(), Box<dyn std::error::Error>> {
        let cases = [
            ("a.rs", "// This should trigger.\n/// This should trigger.\n/* This should trigger. */\nfn f() {}\n", 3),
            ("a.go", "// This should trigger.\n/* This should trigger. */\npackage a\n", 2),
            ("a.java", "// This should trigger.\n/* This should trigger. */\nclass A {}\n", 2),
            ("a.kt", "// This should trigger.\n/* This should trigger. */\nclass A\n", 2),
            ("a.swift", "// This should trigger.\n/* This should trigger. */\nlet x = 1\n", 2),
            ("a.dart", "// This should trigger.\n/// This should trigger.\nvoid f() {}\n", 2),
            ("a.lua", "-- This should trigger.\nlocal x = 1\n", 1),
            ("a.sql", "-- This should trigger.\nSELECT 1;\n", 1),
            ("a.scss", "// This should trigger.\n/* This should trigger. */\na {}\n", 2),
            ("a.rb", "# This should trigger.\nx = 1\n", 1),
            ("a.c", "// This should trigger.\nint x;\n", 1),
        ];
        for (name, text, count) in cases {
            let found = comments_of(name, text).ok_or("missing comments")?;
            assert_eq!(found.len(), count, "{name}");
            assert!(found.values().all(|c| c.text == "This should trigger."), "{name} {found:?}");
        }
        Ok(())
    }

    #[test]
    fn block_doc_comments_get_a_doc_marker_on_every_path() -> Result<(), Box<dyn std::error::Error>> {
        let text = "/** Docs. */\n/*! Docs. */\n/**/\n/* Docs. */\n";
        for name in ["a.ts", "a.jsonc"] {
            let found = comments_of(name, text).ok_or("missing comments")?;
            let markers: Vec<&str> =
                found.values().filter(|c| !c.text.trim().is_empty()).map(|c| c.marker.as_str()).collect();
            assert_eq!(markers, ["/**", "/*!", "/*"], "{name}");
            assert_eq!(found[&1].text, "Docs.", "{name}");
        }
        Ok(())
    }

    #[test]
    fn readable_covers_treesitter_languages_and_skips_markdown() {
        for name in ["a.go", "a.c", "a.tsx", "a.java", "a.lua", "a.py"] {
            assert!(readable(name), "{name}");
        }
        assert!(!readable("README.md"));
        assert!(!readable("package.json"));
    }
}
