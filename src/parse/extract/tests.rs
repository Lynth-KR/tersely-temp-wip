// SPDX-License-Identifier: MIT

use super::*;
use crate::parse::comments_of;
use crate::parse::language::{CommentDelimiters, compiled_grammar_of};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn language_of(path: &str) -> Option<Language> {
    FileKind::from_name(path).and_then(FileKind::language)
}

/// Reports whether Tersely extracts comments for `path`.
/// It extracts none for a document.
fn extracts_comments(path: &str) -> bool {
    FileKind::from_name(path).is_some_and(|kind| !kind.is_document())
}

#[derive(Debug, PartialEq, Eq)]
struct ExtractedComment {
    kind: CommentKind,
    opener: String,
    lines: Vec<String>,
}

fn shapes(path: &str, text: &str) -> Vec<ExtractedComment> {
    comments_of(path, text)
        .unwrap_or_default()
        .into_iter()
        .map(|comment| ExtractedComment {
            kind: comment.kind,
            opener: comment.syntax_opener().into_owned(),
            lines: comment.lines.into_iter().map(|line| line.text_with_syntax).collect(),
        })
        .collect()
}

fn shape(kind: CommentKind, opener: &str, lines: &[&str]) -> ExtractedComment {
    ExtractedComment { kind, opener: opener.to_string(), lines: lines.iter().map(ToString::to_string).collect() }
}

#[test]
fn a_zsh_file_retains_its_comments_after_a_parameter_flag_and_a_glob_qualifier_contains_none() {
    let text = "print ${(j:,:)arr} # joined\nfiles=(*(#qN^/)) # dirs\n";
    let texts: Vec<Vec<String>> = shapes("a.zsh", text).into_iter().map(|item| item.lines).collect();
    assert_eq!(texts, [vec!["# joined".to_string()], vec!["# dirs".to_string()]]);
}

#[test]
fn language_detection_matches_the_extensions() {
    assert_eq!(language_of("src/main.rs"), Some(Language::Rust));
    assert_eq!(language_of("src/main.c"), Some(Language::C));
    assert_eq!(language_of("include/api.h"), Some(Language::C));
    assert_eq!(language_of("src/main.cpp"), Some(Language::Cpp));
    assert_eq!(language_of("include/api.hpp"), Some(Language::Cpp));
    assert_eq!(language_of("a.cc"), Some(Language::Cpp));
    assert_eq!(language_of("a.cxx"), Some(Language::Cpp));
    assert_eq!(language_of("a.hh"), Some(Language::Cpp));
    assert_eq!(language_of("a.hxx"), Some(Language::Cpp));
    assert_eq!(language_of("a.tpp"), Some(Language::Cpp));
    assert_eq!(language_of("a.ipp"), Some(Language::Cpp));
    assert_eq!(language_of("a.cppm"), Some(Language::Cpp));
    assert_eq!(language_of("a.C"), Some(Language::Cpp));
    assert_eq!(language_of("a.H"), Some(Language::Cpp));
    assert_eq!(language_of("a.m"), Some(Language::ObjectiveC));
    assert_eq!(language_of("a.mm"), Some(Language::ObjectiveC));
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
    assert_eq!(language_of("run.zsh"), Some(Language::Zsh));
    assert_eq!(language_of("a.ps1"), Some(Language::PowerShell));
    assert_eq!(language_of("a.psm1"), Some(Language::PowerShell));
    assert_eq!(language_of("a.psd1"), Some(Language::PowerShell));
    assert_eq!(language_of("app.rb"), Some(Language::Ruby));
    assert_eq!(language_of("init.lua"), Some(Language::Lua));
    assert_eq!(language_of("query.sql"), Some(Language::Sql));
    assert_eq!(language_of("site.css"), Some(Language::Css));
    assert_eq!(language_of("site.scss"), Some(Language::Scss));
    assert_eq!(language_of("a.py"), Some(Language::Python));
    for name in ["a.py", "a.c", "a.hpp", "a.rs", "a.go", "a.tsx", "a.java", "a.lua", "a.toml", ".gitignore"] {
        assert!(extracts_comments(name), "{name}");
    }
    assert!(!extracts_comments("README.md"));
    assert!(!extracts_comments("package.json"));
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
        assert!(extracts_comments(name), "{name} at the root");
        let nested = format!("sub/dir/{name}");
        assert!(extracts_comments(&nested), "{nested}");
    }
}

// A grammar whose ABI the `tree-sitter` crate no longer accepts fails here.
// So the commit that changes the version of `tree-sitter` reveals the break.
#[test]
fn each_grammar_loads_into_tree_sitter() -> TestResult {
    let mut parser = tree_sitter::Parser::new();
    for lang in FileKind::all().filter_map(FileKind::language) {
        let compiled_grammar = compiled_grammar_of(lang);
        parser.set_language(&compiled_grammar.language).map_err(|err| format!("{lang:?}: {err}"))?;
        assert!(compiled_grammar.query.is_some(), "{lang:?} has no comment query");
    }
    Ok(())
}

#[test]
fn each_byte_of_a_line_is_the_source_byte_at_its_place() -> TestResult {
    let cases = [
        (
            "a.rs",
            "//! Crate.\n/// Outer \u{e9}.\nfn f() {\n    /* outer /* inner */ end */\n    let ch = '\"'; // Note.\n}\n",
        ),
        ("a.c", "/**\n * Doc.\n */\nint x; /* a */ /* b */\r\n"),
        ("a.py", "x = 1  # Note.\ndef f():\n    \"\"\"First.\n\n    More.\n    \"\"\"\n"),
        ("a.toml", "key = \"# no\" # Comment.\n/* no block */\n"),
        ("App.svelte", "<script>\nconst s = \"caf\u{e9}\"; // Label.\n</script>\n<!-- Html\n note. -->\n"),
        ("a.lua", "--[==[ a\n b ]==]\n--- c\n"),
    ];
    for (path, text) in cases {
        let lines: Vec<&str> = text.split('\n').map(|line| line.strip_suffix('\r').unwrap_or(line)).collect();
        let comments = comments_of(path, text).ok_or("no comments")?;
        assert!(!comments.is_empty(), "{path}");
        for line in comments.iter().flat_map(|comment| &comment.lines) {
            let source = lines.get(line.number.index()).ok_or("no line")?;
            assert_eq!(source.get(line.start.get()..line.end().get()), Some(line.text_with_syntax.as_str()), "{path}");
        }
    }
    Ok(())
}

#[test]
fn a_swift_comment_that_opens_with_slashes_and_a_star_before_the_first_token_is_found() {
    // tree-sitter-swift reads `//*` and `///*` there as an operator and produces no comment node.
    assert_eq!(
        shapes("a.swift", "///* x\n/// y\nfunc f() {}\n"),
        [shape(CommentKind::Doc, "///", &["///* x", "/// y"])]
    );
    assert_eq!(
        shapes("a.swift", "//***** banner\n// text\nfunc f() {}\n"),
        [shape(CommentKind::Plain, "//", &["//***** banner", "// text"])]
    );
    // The scan finds the lines after another comment, a blank line or a shebang too, and code ends the scan.
    assert_eq!(
        shapes("a.swift", "#!/usr/bin/swift\n// a\n\n  //* b\nimport A\n//* c\n"),
        [
            shape(CommentKind::Plain, "//", &["// a"]),
            shape(CommentKind::Plain, "//", &["//* b"]),
            shape(CommentKind::Plain, "//", &["//* c"]),
        ]
    );
    // If a comment node precedes a `//` on its line, the scan handles that `//`.
    assert_eq!(
        shapes("a.swift", "/* a */ //* b\nfunc f() {}\n"),
        [shape(CommentKind::Plain, "/*", &["/* a */"]), shape(CommentKind::Plain, "//", &["//* b"])]
    );
}

#[test]
fn a_swift_comment_that_the_scan_finds_starts_at_its_byte_in_its_line() {
    let comments = comments_of("a.swift", "// a\n  //* b\n/* c */ //* d\nfunc f() {}\n").unwrap_or_default();
    let starts: Vec<(usize, usize)> =
        comments.iter().flat_map(|comment| &comment.lines).map(|line| (line.number.get(), line.start.get())).collect();
    assert_eq!(starts, [(1, 0), (2, 2), (3, 0), (3, 8)]);
}

#[test]
fn a_run_of_line_comments_with_one_opener_is_one_comment() {
    // A plain comment opens with `//`, the syntax of the language, and the slashes after it are text.
    // So `// Three.` and the `////` lines form one run.
    let text = "/// One.\n/// Two.\n// Three.\n//// Four.\n//// Five.\n\n/// Six.\nfn f() {}\n";
    assert_eq!(
        shapes("a.rs", text),
        [
            shape(CommentKind::Doc, "///", &["/// One.", "/// Two."]),
            shape(CommentKind::Plain, "//", &["// Three.", "//// Four.", "//// Five."]),
            shape(CommentKind::Doc, "///", &["/// Six."]),
        ]
    );
}

#[test]
fn the_compiler_of_swift_reads_extra_slashes_and_stars_as_text_after_the_marker() {
    // `getLineList` in `lib/Markup/LineList.cpp` removes three bytes from a `///` line comment, whatever follows.
    let text = "func z() {}\n/// One.\n//// Two.\n///* Three.\n\n/*** Four. */\n//! Five.\n/*! Six. */\n/**/\n";
    assert_eq!(
        shapes("a.swift", text),
        [
            shape(CommentKind::Doc, "///", &["/// One.", "//// Two.", "///* Three."]),
            shape(CommentKind::Doc, "/**", &["/*** Four. */"]),
            shape(CommentKind::Plain, "//", &["//! Five."]),
            shape(CommentKind::Plain, "/*", &["/*! Six. */"]),
            shape(CommentKind::Doc, "/**", &["/**/"]),
        ]
    );
    // In C#, a line that opens with more than three slashes is a plain `//` comment.
    assert_eq!(shapes("a.cs", "//// Four.\n"), [shape(CommentKind::Plain, "//", &["//// Four."])]);
}

#[test]
fn a_block_comment_after_a_member_of_a_swift_type_is_found() {
    // For that comment, tree-sitter-swift produces a node that is not an extra.
    let text = "struct S {\n    func f() {}\n\n    /** Doc. */\n    func g() {}\n}\n";
    assert_eq!(shapes("a.swift", text), [shape(CommentKind::Doc, "/**", &["/** Doc. */"])]);
}

#[test]
fn a_comment_after_code_is_a_comment_of_its_own() {
    let text = "int x; // One.\n// Two.\nint y; // Three.\n";
    let comments = comments_of("a.c", text).unwrap_or_default();
    let summary: Vec<(bool, usize)> =
        comments.iter().map(|comment| (comment.follows_code, comment.lines.len())).collect();
    assert_eq!(summary, [(true, 1), (false, 1), (true, 1)]);
    assert_eq!(comments[0].lines[0].start, ByteInLine::new(7));
}

#[test]
fn two_comments_on_one_line_are_two_comments_and_a_nested_comment_is_read_once() {
    let text = "/** Outer /* inner */ text. */ /* Later. */\nfn f() {}\n";
    assert_eq!(
        shapes("a.rs", text),
        [
            shape(CommentKind::Doc, "/**", &["/** Outer /* inner */ text. */"]),
            shape(CommentKind::Plain, "/*", &["/* Later. */"]),
        ]
    );
    let comments = comments_of("a.rs", text).unwrap_or_default();
    assert!(!comments[1].follows_code);
}

#[test]
fn the_opener_of_a_block_tells_a_doc_comment_as_the_doc_tool_does() {
    let text = "/** Doc. */\n/*! Doc. */\n/**/\n/* Plain. */\n/*** Stars. ***/\n";
    let openers = |path: &str| -> Vec<(CommentKind, String)> {
        shapes(path, text).into_iter().map(|item| (item.kind, item.opener)).collect()
    };
    let pair = |kind: CommentKind, opener: &str| (kind, opener.to_string());
    assert_eq!(
        openers("a.rs"),
        [
            pair(CommentKind::Doc, "/**"),
            pair(CommentKind::Doc, "/*!"),
            pair(CommentKind::Plain, "/*"),
            pair(CommentKind::Plain, "/*"),
            pair(CommentKind::Plain, "/*")
        ]
    );
    assert_eq!(
        openers("a.java"),
        [
            pair(CommentKind::Doc, "/**"),
            pair(CommentKind::Plain, "/*"),
            pair(CommentKind::Plain, "/*"),
            pair(CommentKind::Plain, "/*"),
            pair(CommentKind::Doc, "/**")
        ]
    );
    // Scala 3 accepts each comment that starts with `/**` as a doc comment, `/**/` too.
    assert_eq!(
        openers("a.scala"),
        [
            pair(CommentKind::Doc, "/**"),
            pair(CommentKind::Plain, "/*"),
            pair(CommentKind::Doc, "/**"),
            pair(CommentKind::Plain, "/*"),
            pair(CommentKind::Doc, "/**")
        ]
    );
    assert_eq!(
        openers("a.jsonc"),
        // JSONC has no doc format, so each block comment opens with `/*`, the syntax of the language.
        [
            pair(CommentKind::Plain, "/*"),
            pair(CommentKind::Plain, "/*"),
            pair(CommentKind::Plain, "/*"),
            pair(CommentKind::Plain, "/*"),
            pair(CommentKind::Plain, "/*")
        ]
    );
}

#[test]
fn jsdoc_reads_a_bang_and_a_star_as_the_opener_of_a_plain_comment() {
    let text = "/** Doc. */\n/*!* Plain. */\n/*! Plain. */\n/*!** Plain. */\n/*!*/\n/*** Plain. */\n/**/\n";
    let openers: Vec<(CommentKind, String)> =
        shapes("a.js", text).into_iter().map(|item| (item.kind, item.opener)).collect();
    let pair = |kind: CommentKind, opener: &str| (kind, opener.to_string());
    assert_eq!(
        openers,
        [
            pair(CommentKind::Doc, "/**"),
            pair(CommentKind::Plain, "/*"),
            pair(CommentKind::Plain, "/*"),
            pair(CommentKind::Plain, "/*"),
            pair(CommentKind::Plain, "/*"),
            pair(CommentKind::Plain, "/*"),
            pair(CommentKind::Plain, "/*"),
        ]
    );
    // The site of JSDoc states that JSDoc ignores a comment that begins with `/*`.
    // JSDoc 4.0.5 converts `/*!*` into `/**` for minifiers only.
    // TypeScript follows TypeDoc, which has no such opener either.
    // A plain comment opens with `/*`, and the `!*` after it is text.
    assert_eq!(shapes("a.ts", "/*!* Plain. */\n")[0].opener, "/*");
}

#[test]
fn the_cgo_preamble_is_no_comment() {
    let text = concat!(
        "package foo\n\n// Package foo wraps x.\n\n",
        "// a\n/*\n#include <x.h>\nstatic int one(void) { return 1; }\n*/\nimport \"C\"\n\n",
        "import (\n\t// b\n\t\"C\"\n\t\"fmt\"\n)\n\n",
        "// c\nimport (\n\t\"C\"\n)\n\n",
        "// d\nimport (\n\t\"os\"\n\t\"C\"\n)\n",
    );
    let texts: Vec<Vec<String>> = shapes("a.go", text).into_iter().map(|item| item.lines).collect();
    assert_eq!(texts, [vec!["// Package foo wraps x.".to_string()], vec!["// d".to_string()]]);
}

#[test]
fn python_produces_its_docstrings_as_doc_comments_and_skips_the_script_metadata() {
    let text = concat!(
        "#!/usr/bin/env python3\n",
        "# /// script\n",
        "# requires-python = '>=3.11'\n",
        "# ///\n",
        "\"\"\"Module doc.\"\"\"\n",
        "def f():\n",
        "    r'''First line.\n\n    Indented.\n    '''\n",
        "    b\"\"\"Not a docstring.\"\"\"\n",
        "    x = 1  # Inline note.\n",
    );
    assert_eq!(
        shapes("a.py", text),
        [
            shape(CommentKind::Doc, "\"\"\"", &["\"\"\"Module doc.\"\"\""]),
            shape(CommentKind::Doc, "r'''", &["r'''First line.", "", "    Indented.", "    '''"]),
            shape(CommentKind::Plain, "#", &["# Inline note."]),
        ]
    );
    assert_eq!(comments_of("a.py", "def broken(:\n    # ok\n"), Some(Vec::new()));
}

#[test]
fn python_produces_additional_docstrings_attribute_docstrings_and_hash_colon_comments() {
    let text = concat!(
        "\"\"\"Module doc.\"\"\"\n",
        "\"\"\"Additional doc.\"\"\"\n",
        "x = 1\n",
        "\"\"\"Attribute of x.\"\"\"\n",
        "#: Before y.\n",
        "#: More.\n",
        "y = 2\n",
        "z = 3  #: After z.\n",
        "#: Documents nothing.\n",
        "\n",
        "# Plain.\n",
        "class C:\n",
        "    a = 1\n",
        "    \"\"\"Attribute a.\"\"\"\n",
        "    def __init__(self):\n",
        "        self.b = 2\n",
        "        \"\"\"Attribute b.\"\"\"\n",
        "    def f(self): \"\"\"On the line of code.\"\"\"\n",
        "    def g(self):\n",
        "        (\"\"\"In parentheses.\"\"\")\n",
    );
    let doc = |opener: &str, line: &str| shape(CommentKind::Doc, opener, &[line]);
    assert_eq!(
        shapes("a.py", text),
        [
            doc("\"\"\"", "\"\"\"Module doc.\"\"\""),
            doc("\"\"\"", "\"\"\"Additional doc.\"\"\""),
            doc("\"\"\"", "\"\"\"Attribute of x.\"\"\""),
            shape(CommentKind::Doc, "#:", &["#: Before y.", "#: More."]),
            doc("#:", "#: After z."),
            shape(CommentKind::Plain, "#", &["#: Documents nothing."]),
            shape(CommentKind::Plain, "#", &["# Plain."]),
            doc("\"\"\"", "\"\"\"Attribute a.\"\"\""),
            doc("\"\"\"", "\"\"\"Attribute b.\"\"\""),
            doc("\"\"\"", "\"\"\"On the line of code.\"\"\""),
            doc("\"\"\"", "\"\"\"In parentheses.\"\"\""),
        ]
    );
}

// `VariableCommentPicker` walks into `if`, `for`, `while`, `with`, `match` and `try`.
// These inputs produce the attribute documentation that a run of `ModuleAnalyzer` of Sphinx 9.2.0 produces.
#[test]
fn python_reads_the_variables_in_compound_statements_as_the_picker_walks_them() {
    let docs = |text: &str| -> Vec<String> {
        shapes("a.py", text)
            .into_iter()
            .filter(|item| item.kind == CommentKind::Doc)
            .map(|item| item.lines[0].clone())
            .collect()
    };
    let text = concat!(
        "x0 = 1\n",
        "try:\n",
        "    \"\"\"x0 by try.\"\"\"\n",
        "    a = 1\n",
        "    \"\"\"a.\"\"\"\n",
        "except E:\n",
        "    b = 1\n",
        "    \"\"\"b, no.\"\"\"\n",
        "else:\n",
        "    c = 1\n",
        "    \"\"\"c.\"\"\"\n",
        "finally:\n",
        "    d = 1\n",
        "    \"\"\"d, no.\"\"\"\n",
        "if p:\n",
        "    e = 1\n",
        "elif q:\n",
        "    f = 1\n",
        "    \"\"\"f.\"\"\"\n",
        "else:\n",
        "    \"\"\"After a string, no.\"\"\"\n",
        "if p:\n",
        "    m = 1\n",
        "else:\n",
        "    \"\"\"m, by else.\"\"\"\n",
        "for i in j:\n",
        "    g = 1\n",
        "    \"\"\"g.\"\"\"\n",
        "with w:\n",
        "    h = 1\n",
        "    \"\"\"h.\"\"\"\n",
        "if p:\n",
        "    \"\"\"First of the block, no.\"\"\"\n",
        "    k = 1\n",
        "\"\"\"After the block, no.\"\"\"\n",
    );
    assert_eq!(
        docs(text),
        [
            "\"\"\"x0 by try.\"\"\"",
            "\"\"\"a.\"\"\"",
            "\"\"\"c.\"\"\"",
            "\"\"\"f.\"\"\"",
            "\"\"\"m, by else.\"\"\"",
            "\"\"\"g.\"\"\"",
            "\"\"\"h.\"\"\"",
        ]
    );
    // `except*` is `ast.TryStar`, which `generic_visit` walks whole.
    let star = "try:\n    pass\nexcept* E:\n    a = 1\n    \"\"\"a.\"\"\"\nfinally:\n    b = 1\n    \"\"\"b.\"\"\"\n";
    assert_eq!(docs(star), ["\"\"\"a.\"\"\"", "\"\"\"b.\"\"\""]);
    // The same walk applies in the body of a class and in `__init__`, and it applies to a `#:` comment too.
    let class = concat!(
        "class C:\n",
        "    if p:\n",
        "        a = 1\n",
        "        \"\"\"a.\"\"\"\n",
        "    def __init__(self):\n",
        "        for i in j:\n",
        "            self.b = 1\n",
        "            \"\"\"b.\"\"\"\n",
        "    def f(self):\n",
        "        if p:\n",
        "            c = 1\n",
        "            \"\"\"c, no.\"\"\"\n",
        "    try:\n",
        "        pass\n",
        "    except E:\n",
        "        #: No.\n",
        "        d = 1\n",
        "    else:\n",
        "        #: Yes.\n",
        "        e = 1\n",
    );
    let class_shapes = shapes("a.py", class);
    let texts: Vec<(CommentKind, &str)> = class_shapes.iter().map(|item| (item.kind, item.lines[0].as_str())).collect();
    assert_eq!(
        texts,
        [
            (CommentKind::Doc, "\"\"\"a.\"\"\""),
            (CommentKind::Doc, "\"\"\"b.\"\"\""),
            (CommentKind::Plain, "#: No."),
            (CommentKind::Doc, "#: Yes."),
        ]
    );
}

// `AssignmentLikeType` of Sphinx 9.2.0 contains `ast.TypeAlias`.
// So a `type` statement of PEP 695 has a docstring and a `#:` comment.
#[test]
fn python_produces_the_docstring_of_a_type_alias() {
    let text = "type A = int\n\"\"\"Alias A.\"\"\"\n#: Alias B.\ntype B = str\n";
    let docs: Vec<String> = shapes("a.py", text)
        .into_iter()
        .filter(|item| item.kind == CommentKind::Doc)
        .map(|item| item.lines[0].clone())
        .collect();
    assert_eq!(docs, ["\"\"\"Alias A.\"\"\"", "#: Alias B."]);
}

// `get_lvar_names` of `sphinx/pycode/parser.py` (Sphinx 9.2.0) raises `TypeError` for a subscript.
// `visit_Expr` then records no comment.
// A run of `ModuleAnalyzer` on these inputs produces no attribute documentation.
#[test]
fn python_produces_no_attribute_docstring_for_a_target_that_declares_no_variable() {
    assert_eq!(shapes("a.py", "values[0] = 1\n\"\"\"Subscript label.\"\"\"\n"), Vec::new());
    assert_eq!(shapes("a.py", "a.b = 1\n\"\"\"Attribute label.\"\"\"\n"), Vec::new());
    let class = concat!(
        "class C:\n",
        "    def __init__(self, other):\n",
        "        local = 1\n",
        "        \"\"\"Local label.\"\"\"\n",
        "        other.x = 2\n",
        "        \"\"\"Other label.\"\"\"\n",
        "        self.y = 3\n",
        "        \"\"\"Instance label.\"\"\"\n",
    );
    assert_eq!(shapes("a.py", class), [shape(CommentKind::Doc, "\"\"\"", &["\"\"\"Instance label.\"\"\""])]);
    // For an `__init__` outside a class, the parser of Sphinx stores nothing (`get_qualname_for`).
    assert_eq!(shapes("a.py", "def __init__():\n    local = 2\n    \"\"\"Local label.\"\"\"\n"), Vec::new());
}

// `AfterCommentParser` of `sphinx/pycode/parser.py` reads the comment that follows the end of the assignment, and `;`
// ends the right-hand value before it.
#[test]
fn python_attaches_a_hash_colon_comment_after_code_only_right_after_the_assignment() {
    let shapes_of = |text: &str| shapes("a.py", text);
    assert_eq!(
        shapes_of("a = 1; print(a)  #: Does *not* document a variable.\n"),
        [shape(CommentKind::Plain, "#", &["#: Does *not* document a variable."])]
    );
    assert_eq!(
        shapes_of("a = 1;  #: After a semicolon.\n"),
        [shape(CommentKind::Plain, "#", &["#: After a semicolon."])]
    );
    assert_eq!(shapes_of("a = 1  #: Right after.\n"), [shape(CommentKind::Doc, "#:", &["#: Right after."])]);
    assert_eq!(
        shapes_of("a = (1,\n     2)  #: After a bracket.\n"),
        [shape(CommentKind::Doc, "#:", &["#: After a bracket."])]
    );
    assert_eq!(shapes_of("v[0] = 1  #: Subscript.\n"), [shape(CommentKind::Plain, "#", &["#: Subscript."])]);
    assert_eq!(shapes_of("#: Before.\nv[0] = 1\n"), [shape(CommentKind::Plain, "#", &["#: Before."])]);
    assert_eq!(shapes_of("x = 1; #: Not first.\n"), [shape(CommentKind::Plain, "#", &["#: Not first."])]);
}

// `_collect_doc_comment` of Sphinx 9.2.0 collects the `#:` lines that touch the assignment.
// It also collects a `#:` comment after the code, and it looks for that comment first.
// Runs of `ModuleAnalyzer` (Sphinx 9.2.0) on these inputs produce no documentation for the first input.
// They produce `Doc.`, `After.`, `B.` and `B.` for the others.
#[test]
fn python_attaches_only_the_hash_colon_lines_that_touch_the_variable() {
    let plain = |text: &str| shape(CommentKind::Plain, "#", &[text]);
    assert_eq!(
        // These `#:` lines document nothing, so they are plain `#` comments that form one run with `# plain`.
        shapes("a.py", "#: Intro::\n#:\n#:     literal\n# plain\nx = 1\n"),
        [shape(CommentKind::Plain, "#", &["#: Intro::", "#:", "#:     literal", "# plain"])]
    );
    assert_eq!(
        shapes("a.py", "# plain\n#: Doc.\nx = 1\n"),
        [shape(CommentKind::Plain, "#", &["# plain"]), shape(CommentKind::Doc, "#:", &["#: Doc."])]
    );
    assert_eq!(
        shapes("a.py", "#: Before.\nx = 1  #: After.\n"),
        [plain("#: Before."), shape(CommentKind::Doc, "#:", &["#: After."])]
    );
    assert_eq!(shapes("a.py", "#: A.\n\n#: B.\nx = 1\n"), [plain("#: A."), shape(CommentKind::Doc, "#:", &["#: B."])]);
    assert_eq!(
        shapes("a.py", "#: A.\n# plain\n#: B.\nx = 1\n"),
        [shape(CommentKind::Plain, "#", &["#: A.", "# plain"]), shape(CommentKind::Doc, "#:", &["#: B."])]
    );
}

#[test]
fn python_marks_the_string_after_an_assignment_as_the_docstring_of_a_variable() {
    let text = concat!(
        "\"\"\"Module.\"\"\"\n",
        "\"\"\"Additional.\"\"\"\n",
        "x = 1\n",
        "\"\"\"Of x.\"\"\"\n",
        "\"\"\"Additional of x.\"\"\"\n",
        "class C:\n",
        "    \"\"\"Class.\"\"\"\n",
        "    a = 1\n",
        "    \"\"\"Of a.\"\"\"\n",
        "    def f(self):\n",
        "        \"\"\"Function.\"\"\"\n",
    );
    let docstrings: Vec<(String, bool)> = comments_of("a.py", text)
        .unwrap_or_default()
        .into_iter()
        .map(|comment| {
            (
                comment.lines[0].text_with_syntax.clone(),
                comment.form.docstring_kind().is_some_and(DocstringKind::documents_variable),
            )
        })
        .collect();
    let expected = [
        ("\"\"\"Module.\"\"\"", false),
        ("\"\"\"Additional.\"\"\"", false),
        ("\"\"\"Of x.\"\"\"", true),
        ("\"\"\"Additional of x.\"\"\"", false),
        ("    \"\"\"Class.\"\"\"", false),
        ("    \"\"\"Of a.\"\"\"", true),
        ("        \"\"\"Function.\"\"\"", false),
    ];
    assert_eq!(docstrings.len(), expected.len(), "{docstrings:?}");
    for ((text, is_variable), (expected_text, expected_variable)) in docstrings.iter().zip(expected) {
        assert_eq!((text.trim_start(), *is_variable), (expected_text.trim_start(), expected_variable));
    }
}

// `ast.get_docstring` reads the concatenated string as the docstring.
// A string right after it is an additional docstring.
#[test]
fn python_produces_the_strings_in_a_row_as_one_docstring_and_the_string_after_it_as_an_additional_one() {
    assert_eq!(
        shapes("a.py", "(\"First \" \"part.\")\n\"\"\"Additional label.\"\"\"\n"),
        [
            shape(CommentKind::Doc, "\"", &["\"First \" \"part.\""]),
            shape(CommentKind::Doc, "\"\"\"", &["\"\"\"Additional label.\"\"\""])
        ]
    );
    assert_eq!(
        shapes("a.py", "\"one\" \"two\"\n\"\"\"Additional label.\"\"\"\n"),
        [
            shape(CommentKind::Doc, "\"", &["\"one\" \"two\""]),
            shape(CommentKind::Doc, "\"\"\"", &["\"\"\"Additional label.\"\"\""])
        ]
    );
    // A bytes literal or an f-string among the parts produces no string constant.
    assert_eq!(shapes("a.py", "\"one\" f\"two\"\n\"\"\"Not a docstring.\"\"\"\n"), Vec::new());
}

#[test]
fn python_produces_the_lines_of_strings_in_a_row_with_what_lies_between_them() {
    let text = "def a():\n    (\"one \"  # a note\n     'two')\n";
    assert_eq!(shapes("a.py", text), [shape(CommentKind::Doc, "\"", &["\"one \"  # a note", "     'two'"])]);
}

#[test]
fn python_produces_no_docstring_for_a_bytes_literal_an_f_string_or_a_t_string() {
    let text = concat!(
        "def a():\n    b\"bytes\"\n",
        "def b():\n    f\"f-string\"\n",
        "def c():\n    t\"t-string\"\n",
        "def d():\n    x = 1\n    \"after code is no docstring of a function\"\n",
    );
    assert_eq!(shapes("a.py", text), Vec::new());
}

#[test]
fn the_fallback_scanner_skips_quotes_and_a_hash_inside_a_word() {
    assert_eq!(
        shapes("CMakeLists.txt", "set(K \"# not a comment\") # Comment.\n"),
        [shape(CommentKind::Plain, "#", &["# Comment."])]
    );
    assert_eq!(shapes("Dockerfile", "RUN echo a#b\n"), []);
}

#[test]
fn a_component_of_svelte_assigns_each_comment_the_kind_of_its_part() {
    let text = concat!(
        "<script module lang=\"ts\">\n/** Module. */\n</script>\n<script>\n// Line.\n</script>\n",
        "<!-- Html\n note. -->\n<p>See https://example.com // text</p>\n<style>\n/* Style. */\n</style>\n"
    );
    let comments: Vec<(CommentKind, String, Option<&str>)> = comments_of("App.svelte", text)
        .unwrap_or_default()
        .into_iter()
        .map(|comment| (comment.kind, comment.syntax_opener().into_owned(), comment.code_kind.map(|part| part.id)))
        .collect();
    let part = |kind: CommentKind, opener: &str, id: &'static str| (kind, opener.to_string(), Some(id));
    assert_eq!(
        comments,
        [
            part(CommentKind::Doc, "/**", "typescript"),
            part(CommentKind::Plain, "//", "typescript"),
            part(CommentKind::Plain, "<!--", "svelte"),
            part(CommentKind::Plain, "/*", "css"),
        ]
    );
    // A `<style>` block of SCSS has line comments.
    let scss = comments_of("App.svelte", "<style lang=\"scss\">\n// Line.\n</style>\n").unwrap_or_default();
    assert_eq!(
        scss.iter()
            .map(|comment| (comment.syntax_opener().into_owned(), comment.code_kind.map(|part| part.id)))
            .collect::<Vec<_>>(),
        [("//".to_string(), Some("scss"))]
    );
    assert_eq!(
        shapes("App.svelte", "<!-- Html\n note. -->\n"),
        [shape(CommentKind::Plain, "<!--", &["<!-- Html", " note. -->"])]
    );
    // Svelte 5.61.1 reads the first `<script>` with a `lang` attribute, and only `ts` selects TypeScript.
    let id = |text: &str| {
        comments_of("App.svelte", text)
            .unwrap_or_default()
            .first()
            .and_then(|comment| comment.code_kind.map(|part| part.id))
    };
    assert_eq!(id("<script lang=\"typescript\">\n/** A. */\n</script>\n"), Some("javascript"));
    assert_eq!(id("<script>\n/** A. */\n</script>\n<script lang=ts>\n</script>\n"), Some("typescript"));
    assert_eq!(id("<script lang=\"js\">\n/** A. */\n</script>\n<script lang=\"ts\">\n</script>\n"), Some("javascript"));
}

#[test]
fn a_hash_outside_a_string_of_toml_opens_a_comment_also_inside_a_word() {
    // The "Comment" section of TOML 1.0.0 states the rule of this test.
    // A hash symbol marks the rest of the line as a comment, except inside a string.
    assert_eq!(
        shapes("Cargo.toml", "key = \"# not a comment\" # Comment.\na#b = 1\n"),
        [shape(CommentKind::Plain, "#", &["# Comment."]), shape(CommentKind::Plain, "#", &["#b = 1"])]
    );
}

#[test]
fn julia_cmake_and_dockerfile_extract_their_comments_from_their_grammars() {
    let texts = |path: &str, text: &str| -> Vec<Vec<String>> {
        shapes(path, text).into_iter().map(|item| item.lines).collect()
    };
    // A `'` after a name is the transpose operator of Julia, and a `'` before a character opens a character literal.
    assert_eq!(
        texts("a.jl", "x = a' # T.\nc = '#'\n#= One\n#= two =#\nthree. =#\ny = a#b\n"),
        [vec!["# T."], vec!["#= One", "#= two =#", "three. =#"], vec!["#b"]]
    );
    assert_eq!(shapes("a.jl", "#= x =#\n")[0].opener, "#=");
    assert_eq!(
        texts("CMakeLists.txt", "set(K \"# no\") # C.\nmessage(a#b)\n#[=[ One\n]] two ]=]\n"),
        [vec!["# C."], vec!["#b)"], vec!["#[=[ One", "]] two ]=]"]]
    );
    assert_eq!(shapes("CMakeLists.txt", "#[=[ x ]=]\n")[0].opener, "#[=[");
    // A line of a heredoc of a Dockerfile is not a comment, and neither is a `#` after an instruction.
    assert_eq!(
        texts("Dockerfile", "  # Indented.\nRUN echo a #b\nRUN <<EOF\n# In heredoc\nEOF\n"),
        [vec!["# Indented."]]
    );
}

#[test]
fn an_ignore_list_recognizes_a_comment_where_its_tool_does() {
    assert_eq!(shapes(".gitignore", "# C.\n #pattern\na#b\n"), [shape(CommentKind::Plain, "#", &["# C."])]);
    assert_eq!(shapes(".vscodeignore", "  # C.\na #b\n"), [shape(CommentKind::Plain, "#", &["# C."])]);
}

#[test]
fn a_doc_comment_of_php_opens_with_two_stars_and_a_blank() {
    let text = "<p><!-- html --></p><?php\n/** A. */\n/**x b */\n/***/\n/**/\n# c\n// d ?><i>e</i><?php\n#[Attr] // f\n$a = 1; /** g */\n/**\th */\n/** never closed\n";
    assert_eq!(
        shapes("a.php", text),
        [
            shape(CommentKind::Doc, "/**", &["/** A. */"]),
            shape(CommentKind::Plain, "/*", &["/**x b */"]),
            shape(CommentKind::Plain, "/*", &["/***/"]),
            shape(CommentKind::Plain, "/*", &["/**/"]),
            shape(CommentKind::Plain, "#", &["# c"]),
            shape(CommentKind::Plain, "//", &["// d "]),
            shape(CommentKind::Plain, "//", &["// f"]),
            shape(CommentKind::Doc, "/**", &["/** g */"]),
            shape(CommentKind::Doc, "/**", &["/**\th */"]),
        ]
    );
    assert_eq!(language_of("index.php"), Some(Language::Php));
}

#[test]
fn the_openers_of_lua_and_ruby_are_their_own() {
    assert_eq!(
        shapes("a.lua", "--[==[ a ]==]\n---@param x number\n--- More.\n"),
        [
            shape(CommentKind::Plain, "--[==[", &["--[==[ a ]==]"]),
            shape(CommentKind::Doc, "---", &["---@param x number", "--- More."])
        ]
    );
    assert_eq!(
        shapes("a.rb", "x = 1\n=begin rdoc\nA note.\n=end\n## Doc.\n"),
        [
            shape(CommentKind::Plain, "=begin", &["=begin rdoc", "A note.", "=end"]),
            shape(CommentKind::Plain, "#", &["## Doc."])
        ]
    );
}

#[test]
fn a_line_comment_that_a_backslash_continues_retains_its_lines() {
    let text = "// Run it as\n//   blaze run \\\n//     examples/cpp/a \\\n  -- --mode latex\nint x;\n";
    assert_eq!(
        shapes("a.cpp", text),
        [shape(
            CommentKind::Plain,
            "//",
            &["// Run it as", "//   blaze run \\", "//     examples/cpp/a \\", "  -- --mode latex"]
        )]
    );
}

#[test]
fn objective_c_reads_the_doc_openers_of_clang_and_a_banner_as_a_plain_comment() {
    let text = concat!(
        "/// Three.\n",
        "\n",
        "//// Four.\n",
        "//! Excl.\n",
        "// Plain.\n",
        "/** Doc. */\n",
        "/*** Stars. */\n",
        "/**/\n",
        "/*! Bang. */\n",
        "/* Plain. */\n",
        "NSString *s = @\"http://example.com\";\n",
    );
    assert_eq!(
        shapes("a.m", text),
        [
            shape(CommentKind::Doc, "///", &["/// Three."]),
            shape(CommentKind::Plain, "//", &["//// Four."]),
            shape(CommentKind::Doc, "//!", &["//! Excl."]),
            shape(CommentKind::Plain, "//", &["// Plain."]),
            shape(CommentKind::Doc, "/**", &["/** Doc. */"]),
            shape(CommentKind::Plain, "/*", &["/*** Stars. */"]),
            shape(CommentKind::Plain, "/*", &["/**/"]),
            shape(CommentKind::Doc, "/*!", &["/*! Bang. */"]),
            shape(CommentKind::Plain, "/*", &["/* Plain. */"]),
        ]
    );
    // clang merges a `///` after code with the `///` lines below it, and DocC reads them as one comment.
    assert_eq!(
        shapes("a.m", "int x; /// The count.\n/// It starts at zero.\n"),
        [shape(CommentKind::Doc, "///", &["/// The count.", "/// It starts at zero."])]
    );
}

#[test]
fn a_lua_empty_line_comment_before_a_block_comment_separates_cleanly() {
    // In `tree-sitter-lua` 0.5.0, an empty `--` before whitespace and `--[=*[` nests the block comment inside the line
    // comment node.
    // Its `grammar.js` omits `token.immediate`, and `src/scanner.c` skips newlines before scanning block comments.
    // Extraction separates the line comment so every line of a line comment still opens with `--`.
    let text = "-- First.\n--\n\n--[[\nBlock body.\n\nSecond paragraph.\n]]\n";
    assert_eq!(
        shapes("a.lua", text),
        [
            shape(CommentKind::Plain, "--", &["-- First.", "--"]),
            shape(CommentKind::Plain, "--[[", &["--[[", "Block body.", "", "Second paragraph.", "]]"]),
        ]
    );

    // For chained `--[[ ... ]]--` banners, extraction must undo the nesting of every block comment so each trailing
    // `--` has `follows_code` false.
    let chained = concat!(
        "\t--[[ First section ]]--\n",
        "\t\n",
        "\t--[[ Second section ]]--\n",
        "\t\n",
        "\t--[[ Third section ]]--\n",
    );
    let chained_comments = comments_of("a.lua", chained).unwrap_or_default();
    assert_eq!(
        shapes("a.lua", chained),
        [
            shape(CommentKind::Plain, "--[[", &["--[[ First section ]]"]),
            shape(CommentKind::Plain, "--", &["--"]),
            shape(CommentKind::Plain, "--[[", &["--[[ Second section ]]"]),
            shape(CommentKind::Plain, "--", &["--"]),
            shape(CommentKind::Plain, "--[[", &["--[[ Third section ]]"]),
            shape(CommentKind::Plain, "--", &["--"]),
        ]
    );
    assert!(chained_comments.iter().all(|comment| !comment.follows_code), "{chained_comments:?}");

    // Code after a trailing `--` and after the following block comment must preserve `follows_code` and stay code.
    let with_code = "local a = 1 --\n\n--[[ Note. ]] local b = 2\n";
    let code_comments = comments_of("a.lua", with_code).unwrap_or_default();
    assert_eq!(
        shapes("a.lua", with_code),
        [shape(CommentKind::Plain, "--", &["--"]), shape(CommentKind::Plain, "--[[", &["--[[ Note. ]]"])]
    );
    assert!(code_comments[0].follows_code);
    assert!(!code_comments[1].follows_code);

    // `-- --[[` on one line is a line comment in Lua, so following lines remain code.
    let same_line = "-- --[[\nlocal x = 1\n]]\n";
    assert_eq!(shapes("a.lua", same_line), [shape(CommentKind::Plain, "--", &["-- --[["])]);
}

/// Wraps a comment snippet in the minimal host syntax required by `kind` so its parser reads the comment.
fn snippet_for(kind: FileKind, comment: &str) -> String {
    if kind.language() == Some(Language::Php) { format!("<?php\n{comment}\n") } else { format!("{comment}\n") }
}

/// Returns the lexical comment delimiter table for a non-document `FileKind`.
fn delimiters_of(kind: FileKind) -> Option<&'static CommentDelimiters> {
    match kind.reading {
        Reading::Code(language) => Some(language.comment_delimiters()),
        Reading::Scanned(syntax) => Some(&syntax.delimiters),
        Reading::Markdown | Reading::Rst => None,
    }
}

#[test]
fn every_lexical_delimiter_of_every_file_kind_extracts_with_its_expected_form() -> TestResult {
    for kind in FileKind::all().filter(|kind| !kind.is_document()) {
        let delimiters = delimiters_of(kind).ok_or("every non-document kind defines comment delimiters")?;
        let mut checked_count = 0usize;
        for &line_kind in delimiters.line_kinds {
            checked_count += 1;
            let source = snippet_for(kind, &format!("{} Sample prose.", line_kind.opener()));
            let comments = comments_with("sample", kind, &source, &DocSyntaxByLanguage::default()).unwrap_or_default();
            assert_eq!(comments.len(), 1, "kind={} line={line_kind:?} source={source:?}", kind.id);
            assert_eq!(comments[0].kind, CommentKind::Plain, "kind={} line={line_kind:?}", kind.id);
            assert_eq!(comments[0].form, CommentForm::Line(line_kind), "kind={} line={line_kind:?}", kind.id);
            assert_eq!(comments[0].doc_marker, None, "kind={} line={line_kind:?}", kind.id);
            assert_eq!(
                comments[0].lines[0].uncommented_text().trim(),
                "Sample prose.",
                "kind={} line={line_kind:?}",
                kind.id
            );
        }
        for &block_syntax in delimiters.block_syntaxes {
            // A bracket of Lua or CMake with `=` signs is a distinct kind.
            // So the test also covers one nonzero count of `=` signs.
            let kind_with_equal_signs = match block_syntax {
                BlockSyntax::LuaLong => Some(BlockCommentKind::LuaLong { equal_sign_count: 2 }),
                BlockSyntax::CMakeBracket => Some(BlockCommentKind::CMakeBracket { equal_sign_count: 2 }),
                BlockSyntax::C
                | BlockSyntax::Html
                | BlockSyntax::Julia
                | BlockSyntax::PowerShell
                | BlockSyntax::RubyEmbdoc => None,
            };
            for block_kind in std::iter::once(block_syntax.shortest_kind()).chain(kind_with_equal_signs) {
                checked_count += 1;
                let comment = if block_kind == BlockCommentKind::RubyEmbdoc {
                    "=begin\nSample prose.\n=end".to_string()
                } else {
                    format!("{} Sample prose. {}", block_kind.opener(), block_kind.closer())
                };
                let source = snippet_for(kind, &comment);
                let comments =
                    comments_with("sample", kind, &source, &DocSyntaxByLanguage::default()).unwrap_or_default();
                assert_eq!(comments.len(), 1, "kind={} block={block_kind:?} source={source:?}", kind.id);
                assert_eq!(comments[0].kind, CommentKind::Plain, "kind={} block={block_kind:?}", kind.id);
                assert_eq!(comments[0].form, CommentForm::Block(block_kind), "kind={} block={block_kind:?}", kind.id);
                assert_eq!(comments[0].doc_marker, None, "kind={} block={block_kind:?}", kind.id);
                let body_line = usize::from(block_kind == BlockCommentKind::RubyEmbdoc);
                assert_eq!(
                    comments[0].lines[body_line].uncommented_text().trim(),
                    "Sample prose.",
                    "kind={} block={block_kind:?}",
                    kind.id
                );
            }
        }
        assert!(checked_count > 0, "kind={} has no comment delimiters", kind.id);
    }
    Ok(())
}

#[test]
fn every_extensible_delimiter_of_every_file_kind_extracts_as_a_custom_doc_comment() -> TestResult {
    use crate::parse::formats::{CustomDocFormat, DocFormatByLanguage, DocFormatEntry, LayerTags};

    for kind in FileKind::all().filter(|kind| !kind.is_document()) {
        let delimiters = delimiters_of(kind).ok_or("every non-document kind defines comment delimiters")?;
        for &line_kind in delimiters.line_kinds {
            let marker = format!("{}:", line_kind.opener());
            if !line_kind.is_extensible() {
                assert!(classify_custom_marker(kind, &marker).is_err(), "kind={} marker={marker:?}", kind.id);
                continue;
            }
            assert_eq!(
                classify_custom_marker(kind, &marker),
                Ok(CustomMarkerKind::Line),
                "kind={} marker={marker:?}",
                kind.id
            );
            let custom = CustomDocFormat::new(kind, vec![marker.clone()], LayerTags::default())
                .map_err(|error| format!("kind={} marker={marker:?}: {error:?}", kind.id))?;
            let formats =
                DocFormatByLanguage::from_entries(BTreeMap::from([(kind.id, DocFormatEntry::Custom(custom))]));
            let source = snippet_for(kind, &format!("{marker} Sample prose."));
            let comments =
                comments_with("sample", kind, &source, &formats.doc_syntax_by_language()).unwrap_or_default();
            assert_eq!(comments.len(), 1, "kind={} marker={marker:?}", kind.id);
            assert_eq!(comments[0].kind, CommentKind::Doc, "kind={} marker={marker:?}", kind.id);
            assert_eq!(comments[0].form, CommentForm::Line(line_kind), "kind={} marker={marker:?}", kind.id);
            assert_eq!(comments[0].doc_marker.as_deref(), Some(marker.as_str()), "kind={}", kind.id);
            assert_eq!(
                comments[0].lines[0].uncommented_text().trim(),
                "Sample prose.",
                "kind={} marker={marker:?}",
                kind.id
            );
        }
        for &block_syntax in delimiters.block_syntaxes {
            if !block_syntax.is_extensible() {
                continue;
            }
            let marker = format!("{}:", block_syntax.shortest_opener());
            assert_eq!(
                classify_custom_marker(kind, &marker),
                Ok(CustomMarkerKind::Block),
                "kind={} marker={marker:?}",
                kind.id
            );
            let custom = CustomDocFormat::new(kind, vec![marker.clone()], LayerTags::default())
                .map_err(|error| format!("kind={} marker={marker:?}: {error:?}", kind.id))?;
            let formats =
                DocFormatByLanguage::from_entries(BTreeMap::from([(kind.id, DocFormatEntry::Custom(custom))]));
            let source = snippet_for(kind, &format!("{marker} Sample prose. {}", block_syntax.shortest_closer()));
            let comments =
                comments_with("sample", kind, &source, &formats.doc_syntax_by_language()).unwrap_or_default();
            assert_eq!(comments.len(), 1, "kind={} marker={marker:?}", kind.id);
            assert_eq!(comments[0].kind, CommentKind::Doc, "kind={} marker={marker:?}", kind.id);
            assert_eq!(
                comments[0].form,
                CommentForm::Block(block_syntax.shortest_kind()),
                "kind={} marker={marker:?}",
                kind.id
            );
            assert_eq!(comments[0].doc_marker.as_deref(), Some(marker.as_str()), "kind={}", kind.id);
            assert_eq!(
                comments[0].lines[0].uncommented_text().trim(),
                "Sample prose.",
                "kind={} marker={marker:?}",
                kind.id
            );
        }
    }
    Ok(())
}

#[test]
fn python_docstrings_record_their_prefix_and_quotation_marks_in_comment_form() {
    let prefixes = [
        (DocstringPrefix::None, ""),
        (DocstringPrefix::LowerR, "r"),
        (DocstringPrefix::UpperR, "R"),
        (DocstringPrefix::LowerU, "u"),
        (DocstringPrefix::UpperU, "U"),
    ];
    let quotes =
        [DocstringQuote::Single, DocstringQuote::Double, DocstringQuote::TripleSingle, DocstringQuote::TripleDouble];
    for (prefix, prefix_text) in prefixes {
        for quote in quotes {
            let source = format!("def f():\n    {}{}Sample prose.{}\n", prefix_text, quote.as_str(), quote.as_str());
            let comments = comments_of("a.py", &source).unwrap_or_default();
            assert_eq!(comments.len(), 1, "prefix={prefix:?} quote={quote:?}");
            assert_eq!(comments[0].kind, CommentKind::Doc);
            assert_eq!(
                comments[0].form,
                CommentForm::Docstring(DocstringSyntax { kind: DocstringKind::Item, prefix, quote })
            );
            assert_eq!(comments[0].doc_marker, None);
            assert_eq!(comments[0].syntax_opener(), format!("{}{}", prefix_text, quote.as_str()));
            assert_eq!(comments[0].lines[0].uncommented_text(), "Sample prose.");
        }
    }
}

#[test]
fn an_unclosed_bracket_comment_of_cmake_produces_no_comment_from_its_parts() {
    assert_eq!(shapes("CMakeLists.txt", "set(X\n#[[ Unclosed comment.\n"), []);
}

#[test]
fn an_html_like_comment_of_javascript_is_a_line_comment_without_its_opener() {
    let text = "let a = 1;\n<!-- Opens.\n--> Closes.\n";
    assert_eq!(
        shapes("a.js", text),
        [shape(CommentKind::Plain, "<!--", &["<!-- Opens."]), shape(CommentKind::Plain, "-->", &["--> Closes."])]
    );
    let comments = comments_of("a.js", text).unwrap_or_default();
    let uncommented: Vec<&str> = comments.iter().map(|comment| comment.lines[0].uncommented_text()).collect();
    assert_eq!(uncommented, [" Opens.", " Closes."]);
}

#[test]
fn a_double_slash_line_of_css_is_not_a_comment_and_a_double_slash_line_of_scss_is_one() {
    assert_eq!(shapes("a.css", "a { color: red; }\n// Not a comment.\n"), []);
    assert_eq!(
        shapes("a.scss", "a { color: red; }\n// A comment.\n"),
        [shape(CommentKind::Plain, "//", &["// A comment."])]
    );
}

#[test]
fn a_comment_line_converts_its_offsets_to_offsets_of_its_source_line_and_back() {
    let comments = comments_of("a.py", "x = '\u{e9}'  # \u{e9} done.\n").unwrap_or_default();
    let line = &comments[0].lines[0];
    // The comment starts after `x = 'é'  `, which has 9 characters in 10 bytes.
    assert_eq!(line.start, ByteInLine::new(10));
    assert_eq!(line.source_offset_of(CommentLineOffset::new(2)), ByteInLine::new(12));
    assert_eq!(line.source_range_of(&line.whole_range()), ByteInLine::new(10)..line.end());
    assert_eq!(line.comment_range_of(&(ByteInLine::new(10)..line.end())), line.whole_range());
    // A source offset before the comment becomes the start of its text.
    assert_eq!(
        line.comment_range_of(&(ByteInLine::ZERO..line.start)),
        CommentLineOffset::ZERO..CommentLineOffset::ZERO
    );
    // A source range past the end of the comment is not a range of its text.
    assert_eq!(line.checked_text_in(&line.comment_range_of(&(line.start..line.end() + 1))), None);
    // The column counts the 9 characters before the comment and the 3 characters of `# é`.
    assert_eq!(line.column_of(line.start + "# \u{e9}".len()), CharColumn::after(CharCount::new(12)));
    assert_eq!(line.text_from(CommentLineOffset::new(2)), "\u{e9} done.");
    assert_eq!(line.place_at(CommentLineOffset::new(2)), Place::new(LineNumber::FIRST, ByteInLine::new(12)));
}
