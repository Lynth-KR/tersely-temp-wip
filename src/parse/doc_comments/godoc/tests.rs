// SPDX-License-Identifier: MIT

use super::*;
use crate::parse::comments_of;
use crate::parse::extract::{CommentKind, go_context};
use crate::parse::ir::blocks::Skip;
use crate::parse::ir::map::Scope;
use crate::text::position::LineNumber;
use std::collections::BTreeMap;
use std::fmt::Write;

/// Formats each block of every Go doc comment group in `text` as `(Scope, shown)`.
/// Backticks enclose code runs, markup runs disappear, and `Break` becomes `|`.
fn read_all(text: &str) -> Vec<(Scope, String)> {
    let comments = comments_of("a.go", text).unwrap_or_default();
    let ctx = go_context(text);
    let mut blocks = Vec::new();
    let mut index = 0;
    while index < comments.len() {
        if comments[index].kind != CommentKind::Doc {
            index += 1;
            continue;
        }
        let mut end = index + 1;
        while end < comments.len()
            && comments[end].kind == CommentKind::Doc
            && comments[end]
                .lines
                .first()
                .zip(comments[end - 1].lines.last())
                .is_some_and(|(next, prev)| next.number <= prev.number.next())
        {
            end += 1;
        }
        let group: Vec<&Comment> = comments[index..end].iter().collect();
        for block in read(&group, &ctx).blocks {
            blocks.push((block.scope, show_block(&block)));
        }
        index = end;
    }
    blocks
}

fn show_block(block: &Block) -> String {
    let mut res = String::new();
    for run in &block.runs {
        match run.kind {
            Kind::Prose => res.push_str(&run.text),
            Kind::Masked => {
                res.push('`');
                res.push_str(&run.text);
                res.push('`');
            }
            Kind::Dropped => {}
            Kind::Break(_) => res.push('|'),
        }
    }
    res
}

/// Formats the runs of `block` with their kinds: `P"prose"`, `C"code"`, `M"markup"` and `B` for a break.
fn show_runs(block: &Block) -> String {
    let runs: Vec<String> = block
        .runs
        .iter()
        .map(|run| match run.kind {
            Kind::Prose => format!("P{:?}", run.text),
            Kind::Masked => format!("C{:?}", run.text),
            Kind::Dropped => format!("M{:?}", run.text),
            Kind::Break(_) => "B".to_string(),
        })
        .collect();
    runs.join(" ")
}

/// Returns the `(line, offset)` of the first byte of each character of the runs of `block`.
fn run_places(block: &Block) -> Vec<(usize, usize)> {
    let mut places = Vec::new();
    for run in &block.runs {
        for (at, _) in run.text.char_indices() {
            if let Some(place) = run.places[at] {
                places.push((place.line.get(), place.offset.get()));
            }
        }
    }
    places
}

fn read_doc_group(text: &str) -> ReaderOutput {
    let comments = comments_of("a.go", text).unwrap_or_default();
    let ctx = go_context(text);
    let group: Vec<&Comment> = comments.iter().filter(|comment| comment.kind == CommentKind::Doc).collect();
    read(&group, &ctx)
}

#[test]
fn which_comments_are_doc_comments() {
    let source = concat!(
        "// License.\n\n",
        "// Package p does things.\npackage p\n\n",
        "// Import note is plain.\nimport \"fmt\"\n\n",
        "// #include <stdlib.h>\nimport \"C\"\n\n",
        "// Fn runs.\nfunc Fn() {\n\t// Local var note is plain.\n\tvar local int\n\t_ = local\n}\n\n",
        "// Method runs.\nfunc (T) Method() {}\n\n",
        "// Const group.\nconst (\n\t// Const spec is plain.\n\tA = 1\n)\n\n",
        "// Var decl.\nvar (\n\t// Var spec is plain.\n\tB = 2\n)\n\n",
        "// Outer type group.\ntype (\n\t// Inner type spec.\n\tT struct {\n\t\t// Field is plain.\n\t\tF int\n\t}\n\t// Inner alias.\n\tU = T\n)\n\n",
        "// Separated by blank.\n\nfunc AfterBlank() {} // After code is plain.\n",
        "// Trailing comment has no decl.\n",
    );
    let comments = comments_of("a.go", source).unwrap_or_default();
    let summary: Vec<(CommentKind, &str)> =
        comments.iter().map(|comment| (comment.kind, comment.lines[0].text_with_syntax.as_str())).collect();
    assert_eq!(
        summary,
        [
            (CommentKind::Plain, "// License."),
            (CommentKind::Doc, "// Package p does things."),
            (CommentKind::Plain, "// Import note is plain."),
            (CommentKind::Doc, "// Fn runs."),
            (CommentKind::Plain, "// Local var note is plain."),
            (CommentKind::Doc, "// Method runs."),
            (CommentKind::Doc, "// Const group."),
            (CommentKind::Plain, "// Const spec is plain."),
            (CommentKind::Doc, "// Var decl."),
            (CommentKind::Plain, "// Var spec is plain."),
            (CommentKind::Doc, "// Outer type group."),
            (CommentKind::Plain, "// Inner type spec."),
            (CommentKind::Plain, "// Field is plain."),
            (CommentKind::Plain, "// Inner alias."),
            (CommentKind::Plain, "// Separated by blank."),
            (CommentKind::Plain, "// After code is plain."),
            (CommentKind::Plain, "// Trailing comment has no decl."),
        ]
    );
}

#[test]
fn the_comment_of_a_type_spec_in_a_group_is_plain() {
    // The page "Go Doc Comments" defines doc comments as those right before top-level declarations.
    // A comment before a spec in a group is not in such a place.
    // `readType` in `go/doc/reader.go` of go1.27.4 reads that comment as the doc of the type.
    // The reader follows the page.
    let source = "package p\n\n// Group doc.\ntype (\n\t// Pair holds two.\n\tPair struct{}\n\t// Alias is Pair.\n\tAlias = Pair\n)\n";
    let comments = comments_of("a.go", source).unwrap_or_default();
    let kinds: Vec<(CommentKind, &str)> =
        comments.iter().map(|comment| (comment.kind, comment.lines[0].text_with_syntax.as_str())).collect();
    assert_eq!(
        kinds,
        [
            (CommentKind::Doc, "// Group doc."),
            (CommentKind::Plain, "// Pair holds two."),
            (CommentKind::Plain, "// Alias is Pair."),
        ]
    );
    assert_eq!(read_all(source), [(Scope::Paragraph, "Group doc.".into())]);
    assert_eq!(go_context(source).declared.keys().map(|number| number.get()).collect::<Vec<_>>(), [1, 4]);
}

#[test]
fn mixed_marker_and_same_line_groups_read_as_one_doc_comment() {
    let line_and_block = "package p\n\n// First line.\n/*\nSecond line.\n*/\nfunc F() {}\n";
    assert_eq!(
        read_all(line_and_block),
        [(Scope::Paragraph, "First line.".into()), (Scope::Paragraph, "Second line.".into())]
    );
    let three_and_two = "package p\n\n/// First line.\n// Second line.\nfunc F() {}\n";
    assert_eq!(read_all(three_and_two), [(Scope::Paragraph, "/ First line.|Second line.".into())]);
    let same_line = "package p\n\n/* First. */ /* Second. */\nfunc F() {}\n";
    assert_eq!(read_all(same_line), [(Scope::Paragraph, "First.|Second.".into())]);
}

#[test]
fn markers_directives_blanks_and_common_indent() {
    let source = concat!(
        "package p\n\n",
        "//\n",
        "// Op is an operator.\t \n",
        "//\n",
        "//\n",
        "//go:generate stringer -type Op\n",
        "//line x.go:1\n",
        "//extern c_op\n",
        "//export go_op\n",
        "// go:generate is text here.\n",
        "//tersely:off\n",
        "// tersely-off\n",
        "//\n",
        "type Op uint8\n",
    );
    let output = read_doc_group(source);
    assert_eq!(
        output.blocks.iter().map(show_block).collect::<Vec<_>>(),
        ["`Op` is an operator.", "go:generate is text here.|tersely-off"]
    );

    let indented_block_comment = "package p\n\n/* Name does a thing.\n\nIt does more.\n*/\nfunc Name() {}\n";
    let indented_output = read_doc_group(indented_block_comment);
    assert_eq!(indented_output.blocks.iter().map(show_block).collect::<Vec<_>>(), ["It does more."]);
    assert_eq!(indented_output.skips, BTreeMap::from([(LineNumber::new(3), Skip::Code)]));

    let stars = "package p\n\n/*\n * Fn draws a thing.\n *\n *    more code\n */\nfunc Fn() {}\n";
    assert_eq!(read_all(stars), [(Scope::Paragraph, "* Fn draws a thing.|*|*    more code".into())]);

    let directives_only = "//go:build linux\npackage p\n";
    let comments = comments_of("a.go", directives_only).unwrap_or_default();
    assert_eq!(comments.iter().map(|comment| comment.kind).collect::<Vec<_>>(), [CommentKind::Doc]);
    let directive_output = read_doc_group(directives_only);
    assert_eq!(directive_output.blocks, Vec::<Block>::new());

    let non_ascii_space = "package p\n\n//\u{a0}One.\n//\n//\u{a0}Two.\nfunc F() {}\n";
    assert_eq!(
        read_all(non_ascii_space),
        [(Scope::Paragraph, "\u{a0}One.".into()), (Scope::Paragraph, "\u{a0}Two.".into())]
    );
}

#[test]
fn byte_places_match_source_bytes() {
    let source = "package p\n\n    //  Caf\u{e9} [io.EOF]\t \n    //  next.\nfunc F() {}\n";
    let output = read_doc_group(source);
    let runs = &output.blocks[0].runs;
    assert_eq!(runs[0].kind, Kind::Prose);
    assert_eq!(runs[0].text, "Caf\u{e9} ");
    let byte_offsets: Vec<usize> = runs[0].places.iter().flatten().map(|place| place.offset.get()).collect();
    assert_eq!(byte_offsets, [8, 9, 10, 11, 11, 13]);
    assert_eq!(runs[1].kind, Kind::Dropped);
    assert_eq!(runs[1].text, "[");
    assert_eq!(runs[1].places[0].map(|place| (place.line.get(), place.offset.get())), Some((3, 14)));
    assert_eq!(runs[2].kind, Kind::Masked);
    assert_eq!(runs[2].text, "io.EOF");
    assert_eq!(runs[2].places[0].map(|place| (place.line.get(), place.offset.get())), Some((3, 15)));
    assert_eq!(runs[3].kind, Kind::Dropped);
    assert_eq!(runs[3].text, "]");
    assert_eq!(runs[3].places[0].map(|place| (place.line.get(), place.offset.get())), Some((3, 21)));
    assert_eq!(runs[4].kind, Kind::Break(crate::parse::ir::blocks::Break::Soft));
    assert_eq!(runs[5].kind, Kind::Prose);
    assert_eq!(runs[5].places[0].map(|place| (place.line.get(), place.offset.get())), Some((4, 8)));
}

#[test]
fn paragraphs_headings_lists_and_code_blocks() {
    let source = concat!(
        "package p\n\n",
        "// Intro.\n//\n",
        "// Usage Notes\n//\n",
        "// # Heading [io.EOF]\n//\n",
        "// Lead:\n//\n",
        "//   - First\n//     1. kept marker\n//   • Bullet\n//\n//     Second para.\n//\n",
        "// Example {\n//\tcode()\n// }\n//\n",
        "// Last.\n",
        "func F() {}\n",
    );
    let output = read_doc_group(source);
    let summary: Vec<(Scope, String)> = output.blocks.iter().map(|block| (block.scope, show_block(block))).collect();
    assert_eq!(
        summary,
        [
            (Scope::Paragraph, "Intro.".into()),
            (Scope::Heading(1), "Usage Notes".into()),
            (Scope::Heading(1), "Heading [io.EOF]".into()),
            (Scope::Paragraph, "Lead:".into()),
            (Scope::ListItem, "First|1. kept marker".into()),
            (Scope::ListItem, "Bullet".into()),
            (Scope::ListItem, "Second para.".into()),
            (Scope::Paragraph, "Last.".into()),
        ]
    );
    assert_eq!(output.lists, [BlockList { lead_block_index: Some(3), item_block_indices: vec![4, 5] }]);
    assert_eq!(
        output.skips,
        BTreeMap::from([
            (LineNumber::new(17), Skip::Code),
            (LineNumber::new(18), Skip::Code),
            (LineNumber::new(19), Skip::Code),
        ])
    );

    assert_eq!(output.blocks[2].runs[0].kind, Kind::Dropped);
    assert_eq!(output.blocks[2].runs[0].text, "# ");
    assert_eq!(output.blocks[4].runs[0].kind, Kind::Dropped);
    assert_eq!(output.blocks[4].runs[0].text, "  - ");

    let recovery = concat!(
        "package p\n\n",
        "// Features:\n",
        "// 1) First item.\n",
        "// 2) Second item\n",
        "//    wrapped.\n",
        "func F() {}\n",
    );
    assert_eq!(
        read_all(recovery),
        [
            (Scope::Paragraph, "Features:".into()),
            (Scope::ListItem, "First item.".into()),
            (Scope::ListItem, "Second item|wrapped.".into()),
        ]
    );
    let backslash = "package p\n\n// Run:\n// cmd \\\n//\t--flag\nfunc F() {}\n";
    let backslash_output = read_doc_group(backslash);
    assert_eq!(backslash_output.blocks.iter().map(show_block).collect::<Vec<_>>(), ["Run:"]);
    assert_eq!(
        backslash_output.skips,
        BTreeMap::from([(LineNumber::new(4), Skip::Code), (LineNumber::new(5), Skip::Code)])
    );
}

#[test]
fn links_doc_links_brackets_urls_and_literal_syntax() {
    let source = concat!(
        "package p\n\n",
        "// Read [Doc], [Parser.Parse], [*bytes.Buffer], [io], [os/sys.File], [the\n",
        "// article] and https://go.dev/doc.\n//\n",
        "// Not [the docs], [0, 125], [x.foo], map[ast.Expr]TypeAndValue, a[Foo]b, +[Foo].\n//\n",
        "// Literal `code` ``quotes'' *bold* _em_ <b>tag</b> &amp; \\esc.\n//\n",
        "// See [Text [Link] and more.\n//\n",
        "// TODO(uid): fix it.\n//\n",
        "// Deprecated: use G.\n//\n",
        "// [the article]: https://go.dev/\n",
        "// [Link]: https://a.b\n",
        "func F() {}\n",
    );
    assert_eq!(
            read_all(source),
            [
                (
                    Scope::Paragraph,
                    "Read `Doc`, `Parser.Parse`, `*bytes.Buffer`, `io`, `os/sys.File`, the|article and `https://go.dev/doc`."
                        .into()
                ),
                (
                    Scope::Paragraph,
                    "Not [the docs], [0, 125], [x.foo], map[ast.Expr]TypeAndValue, a[Foo]b, +[Foo].".into()
                ),
                (Scope::Paragraph, "Literal `code` ``quotes'' *bold* _em_ <b>tag</b> &amp; \\esc.".into()),
                (Scope::Paragraph, "See [Text Link and more.".into()),
                (Scope::Paragraph, "fix it.".into()),
                (Scope::Paragraph, "Deprecated: use G.".into()),
            ]
        );

    // A URL whose scheme the parser does not recognize invalidates a link definition block.
    // A link definition inside a list item produces no block.
    let mixed_definitions = concat!(
        "package p\n\n",
        "// Items:\n//\n",
        "//   - [x]: https://example.com\n",
        "//   - [x]\n//\n",
        "// [a]: http://example.com\n",
        "// [b]: ssh://example.com\n",
        "func F() {}\n",
    );
    let output = read_doc_group(mixed_definitions);
    assert_eq!(
        output.blocks.iter().map(show_block).collect::<Vec<_>>(),
        ["Items:", "x", "[a]: `http://example.com`|[b]: ssh://example.com"]
    );
    assert_eq!(output.lists, [BlockList { lead_block_index: Some(0), item_block_indices: vec![1] }]);

    let definition_precedence = "package p\n\n// [io] is defined.\n//\n// [io]: https://example.com\nfunc F() {}\n";
    assert_eq!(read_all(definition_precedence), [(Scope::Paragraph, "io is defined.".into())]);
}

#[test]
fn a_link_definition_keys_on_the_text_of_the_innermost_bracket() {
    // The page "Go Doc Comments" says that `[Link]` is the link in `[Text [Link]`.
    // `parseLinkedText` of go1.27.4 reads the key `Text Link` there, and the reader follows the page.
    let defined_source = "package p\n\n// See [Text [Link] and more.\n//\n// [Link]: https://a.b\nfunc F() {}\n";
    let output = read_doc_group(defined_source);
    assert_eq!(show_runs(&output.blocks[0]), r#"P"See [Text " M"[" P"Link" M"]" P" and more.""#);
    let long_key_source = "package p\n\n// See [Text [Link] and more.\n//\n// [Text Link]: https://a.b\nfunc F() {}\n";
    let output = read_doc_group(long_key_source);
    assert_eq!(show_runs(&output.blocks[0]), r#"P"See [Text " M"[" C"Link" M"]" P" and more.""#);
    let multiline_source = "package p\n\n// See [a\n// [b] [C].\n//\n// [b]: https://a.b\nfunc F() {}\n";
    let output = read_doc_group(multiline_source);
    assert_eq!(show_runs(&output.blocks[0]), r#"P"See [a" B M"[" P"b" M"]" P" " M"[" C"C" M"]" P".""#);
}

#[test]
fn a_url_that_the_parser_links_is_code() {
    // `autoURL` of go1.27.4 links the schemes `file`, `ftp`, `gopher`, `http`, `https`, `mailto` and `nntp`, and it
    // decides where the URL ends.
    let cases = [
        ("See file://h/don't now.", r#"P"See " C"file://h/don't" P" now.""#),
        ("See gopher://x.com/don't now.", r#"P"See " C"gopher://x.com/don't" P" now.""#),
        ("See nntp://x.com/a;b and it's fine.", r#"P"See " C"nntp://x.com/a;b" P" and it's fine.""#),
        (
            "Visit https://go.dev/doc\u{b97c}don't later.",
            "P\"Visit \" C\"https://go.dev/doc\" P\"\u{b97c}don't later.\"",
        ),
        (
            "See https://go.dev/a(b) and (https://go.dev/c).",
            r#"P"See " C"https://go.dev/a(b)" P" and (" C"https://go.dev/c" P").""#,
        ),
        // GFM links `www.` and the parser does not.
        ("See www.go.dev/x now.", r#"P"See www.go.dev/x now.""#),
    ];
    for (text, runs) in cases {
        let output = read_doc_group(&format!("package p\n\n// {text}\nfunc F() {{}}\n"));
        assert!(output.links_bare_urls);
        assert_eq!(show_runs(&output.blocks[0]), runs, "{text}");
    }
}

#[test]
fn a_url_in_a_heading_or_in_link_text_is_code_by_the_rule_of_gfm() {
    // `parseText` links no URL in a heading, and none in the text of a `[Text]` link (`parseText(..., false)`).
    // By the rule of `doc_comments/README.md`, the reader masks a URL there as GFM does.
    // So `www.` and an address with `@` count too.
    let source = "package p\n\n// # See https://go.dev/a now\n//\n// A [see https://go.dev/b] link.\n//\n// [see https://go.dev/b]: https://x.y\nfunc F() {}\n";
    let output = read_doc_group(source);
    assert_eq!(show_runs(&output.blocks[0]), r##"M"# " P"See " C"https://go.dev/a" P" now""##);
    assert_eq!(show_runs(&output.blocks[1]), r#"P"A " M"[" P"see " C"https://go.dev/b" M"]" P" link.""#);
    let link_with_url = "package p\n\n// A [link text https://go.dev/in] definition use.\n//\n// [link text https://go.dev/in]: https://go.dev/def\nfunc F() {}\n";
    let output = read_doc_group(link_with_url);
    assert_eq!(
        show_runs(&output.blocks[0]),
        r#"P"A " M"[" P"link text " C"https://go.dev/in" M"]" P" definition use.""#
    );
    let heading_with_url = "package p\n\n// # Heading with [Name] and https://go.dev/h and `code`\nfunc F() {}\n";
    let output = read_doc_group(heading_with_url);
    assert_eq!(
        show_runs(&output.blocks[0]),
        r##"M"# " P"Heading with [Name] and " C"https://go.dev/h" P" and `code`""##
    );
    // By the rule of GFM, the punctuation of a sentence ends a URL here, as it does elsewhere.
    let trailing_punctuation = "package p\n\n// # See www.go.dev/x, now (https://go.dev/y).\nfunc F() {}\n";
    let output = read_doc_group(trailing_punctuation);
    assert_eq!(show_runs(&output.blocks[0]), r##"M"# " P"See " C"www.go.dev/x" P", now (" C"https://go.dev/y" P").""##);
}

#[test]
fn a_note_marker_is_markup_and_the_body_is_prose() {
    // The page "Go Doc Comments" specifies the form `MARKER(uid): body`.
    // `readNotes` of go1.27.4 finds a note at the start of a comment.
    let cases = [
        ("// TODO(uid): fix it.\n", r#"M"TODO(uid): " P"fix it.""#),
        ("//BUG(a b)\tfix it.\n", r#"M"BUG(a b)\t" P"fix it.""#),
        ("// NOTE(x) no colon.\n", r#"M"NOTE(x) " P"no colon.""#),
        ("// Run it.\n// FIXME(x): then.\n", r#"P"Run it." B M"FIXME(x): " P"then.""#),
        ("/* TODO(\u{c5}a): block. */\n", "M\"TODO(\u{c5}a): \" P\"block.\""),
        // A marker has two letters or more, and a uid has one character or more.
        ("// T(x): one letter.\n", r#"P"T(x): one letter.""#),
        ("// TODO(): empty.\n", r#"P"TODO(): empty.""#),
        ("// Todo(x): lower.\n", r#"P"Todo(x): lower.""#),
        // A note starts a comment, and a doc comment of `///` has no note.
        ("// See TODO(x): inside.\n", r#"P"See TODO(x): inside.""#),
        ("/// TODO(x): triple.\n", r#"P"/ TODO(x): triple.""#),
    ];
    for (comment, runs) in cases {
        let output = read_doc_group(&format!("package p\n\n{comment}func F() {{}}\n"));
        assert_eq!(show_runs(&output.blocks[0]), runs, "{comment:?}");
    }
    let split_marker_output = read_doc_group("package p\n\n/* TODO(a\n b): body. */\nfunc F() {}\n");
    assert_eq!(show_runs(&split_marker_output.blocks[0]), r#"M"TODO(a" B M"b): " P"body.""#);
}

#[test]
fn package_lookup_resolves_through_file_imports_and_package_clause() {
    let source = concat!(
        "// Package mypkg uses [mypkg.Fn], [j.Marshal], [foo.Bar], [dup.X], [io.Reader],\n",
        "// [os/sys.File], not [json.Marshal], not [dotpkg.X], not [unknown.Sym].\n",
        "package mypkg\n\n",
        "import (\n",
        "\tj \"encoding/json\"\n",
        "\t\"example.com/go-foo/v2\"\n",
        "\t. \"example.com/dotpkg\"\n",
        "\t\"a/dup\"\n",
        "\t\"b/dup\"\n",
        "\t\"a/io\"\n",
        "\t\"b/io\"\n",
        ")\n\n",
        "func Fn() {}\n",
    );
    assert_eq!(
            read_all(source),
            [(
                Scope::Paragraph,
                "Package mypkg uses `mypkg.Fn`, `j.Marshal`, `foo.Bar`, [dup.X], `io.Reader`,|`os/sys.File`, not [json.Marshal], not [dotpkg.X], not [unknown.Sym]."
                    .into()
            )]
        );
}

#[test]
fn opening_declared_name_is_code_after_optional_article() {
    let cases = [
        ("// Client does a thing.\nfunc Client() {}\n", "`Client` does a thing."),
        ("// A Client does a thing.\ntype Client int\n", "A `Client` does a thing."),
        ("// An Error occurs.\nvar Error error\n", "An `Error` occurs."),
        ("// The Value is one.\nconst Value = 1\n", "The `Value` is one."),
        ("// Run's behavior.\nfunc (T) Run() {}\n", "`Run`'s behavior."),
        ("// # Client heading\nfunc Client() {}\n", "`Client` heading"),
        ("//   - Client item\n//     more.\nfunc Client() {}\n", "`Client` item|more."),
        ("// ClientPool does a thing.\nfunc Client() {}\n", "ClientPool does a thing."),
        ("//\tClient code.\n//\n// Client again.\nfunc Client() {}\n", "Client again."),
        ("// mypkg does a thing.\npackage mypkg\n", "`mypkg` does a thing."),
        ("// Package mypkg does a thing.\npackage mypkg\n", "Package mypkg does a thing."),
    ];
    for (source, expected) in cases {
        let output = read_doc_group(source);
        assert_eq!(output.blocks.len(), 1, "{source}");
        assert_eq!(show_block(&output.blocks[0]), expected, "{source}");
    }
}

#[test]
fn a_byte_order_mark_at_the_start_of_the_file_is_no_code() {
    // go1.27.4 `go/scanner` skips the byte order mark at offset 0.
    // So `go/parser` treats the comment on line 1 as the doc comment of the package clause.
    let source = "\u{feff}// bom doc\npackage p\n\n// F does.\nfunc F() {}\n";
    let comments = comments_of("a.go", source).unwrap_or_default();
    let kinds: Vec<(CommentKind, &str)> =
        comments.iter().map(|comment| (comment.kind, comment.lines[0].text_with_syntax.as_str())).collect();
    assert_eq!(kinds, [(CommentKind::Doc, "// bom doc"), (CommentKind::Doc, "// F does.")]);
    assert_eq!(read_all(source), [(Scope::Paragraph, "bom doc".into()), (Scope::Paragraph, "`F` does.".into())]);
    let bom_before_package = "\u{feff}package p\n\n// F does.\nfunc F() {}\n";
    assert_eq!(read_all(bom_before_package), [(Scope::Paragraph, "`F` does.".into())]);
}

#[test]
fn a_carriage_return_inside_a_comment_is_no_text() {
    // go1.27.4 `go/scanner` removes each carriage return of a comment, so `CommentGroup.Text` of `// a\rb` is "ab\n"
    // and that of `/* a\rb */` is " ab\n".
    // A `/* */` comment retains the carriage return of `*\r/`, and the last carriage return of a run `*\r\r/`.
    type Case = (&'static str, &'static str, &'static [(usize, usize)]);
    let cases: [Case; 8] = [
        ("// a\rb\n", r#"P"ab""#, &[(3, 3), (3, 5)]),
        ("/* a\rb */\n", r#"P"ab""#, &[(3, 3), (3, 5)]),
        ("// a\rb\r\n", r#"P"ab""#, &[(3, 3), (3, 5)]),
        ("// a\r\n// b\r\n", r#"P"a" B P"b""#, &[(3, 3), (4, 3)]),
        ("/* a\r\n b\r\n*/\r\n", r#"P"a" B P"b""#, &[(3, 3), (4, 1)]),
        ("/* a *\r/ b */\n", "P\"a *\\r/ b\"", &[(3, 3), (3, 4), (3, 5), (3, 6), (3, 7), (3, 8), (3, 9)]),
        ("/* a *\r\r/ b */\n", "P\"a *\\r/ b\"", &[(3, 3), (3, 4), (3, 5), (3, 7), (3, 8), (3, 9), (3, 10)]),
        ("//\r line x\n//\rgo:build y\n", r#"P"line x""#, &[(3, 4), (3, 5), (3, 6), (3, 7), (3, 8), (3, 9)]),
    ];
    for (comment, runs, places) in cases {
        let source = format!("package p\n\n{comment}func F() {{}}\n");
        let output = read_doc_group(&source);
        assert_eq!(output.blocks.len(), 1, "{source:?}");
        assert_eq!(show_runs(&output.blocks[0]), runs, "{source:?}");
        assert_eq!(run_places(&output.blocks[0]), places, "{source:?}");
    }
}

#[test]
fn two_declarations_on_one_line_document_the_first() {
    // `go/parser` assigns the comment before the line to the first declaration only, so the name of the second
    // declaration is not an opening name.
    let cases = [
        ("// F does x.\nfunc F() {}; func G() {}\n", "`F` does x."),
        ("// G does x.\nfunc F() {}; func G() {}\n", "G does x."),
        ("// y does x.\npackage p; var y int\n", "y does x."),
        ("// p does x.\npackage p; var y int\n", "`p` does x."),
    ];
    for (source, expected) in cases {
        let output = read_doc_group(source);
        assert_eq!(show_block(&output.blocks[0]), expected, "{source}");
    }
}

#[test]
fn several_comments_on_one_line_retain_their_prose() {
    // `go/parser` groups the comments of one line, and each retains its text.
    let output = read_doc_group("package p\n\n/* x */ /* y */ // z\nfunc F() {}\n");
    assert_eq!(output.blocks.iter().map(show_block).collect::<Vec<_>>(), ["z"]);
}

#[test]
fn a_block_comment_contains_no_directive() {
    // go1.27.4 `CommentGroup.Text` runs `isDirective` on `//` comments only.
    let source = "package p\n\n/*line a.go:1*/\n/*go:build x*/ // y\nfunc F() {}\n";
    assert_eq!(read_all(source), [(Scope::Paragraph, "line a.go:1|go:build x|y".into())]);
}

#[test]
fn a_comment_after_code_or_on_the_line_of_a_declaration_is_plain() {
    let cases = [
        "package p\n\nvar x int // note\nfunc F() {}\n",
        "package p\n\nimport \"fmt\" // note\nfunc F() { fmt.Println() }\n",
        "package p\n\n/* note */ func F() {}\n",
        "package p\n\ntype I interface {\n\t// M does.\n\tM()\n}\n",
    ];
    for source in cases {
        let comments = comments_of("a.go", source).unwrap_or_default();
        let kinds: Vec<CommentKind> = comments.iter().map(|comment| comment.kind).collect();
        assert_eq!(kinds, [CommentKind::Plain], "{source}");
    }
}

#[test]
fn markup_and_code_runs_retain_their_kind() {
    let source = concat!(
        "package p\n\n",
        "// See [the docs] and [io.EOF].\n//\n",
        "// # Heading\n//\n",
        "// Steps:\n//\n",
        "//   1. First\n//   2) Second\n//\n",
        "// [the docs]: https://go.dev/\n",
        "func F() {}\n",
    );
    let output = read_doc_group(source);
    let formatted_runs: Vec<String> = output.blocks.iter().map(show_runs).collect();
    assert_eq!(
        formatted_runs,
        [
            r#"P"See " M"[" P"the docs" M"]" P" and " M"[" C"io.EOF" M"]" P".""#,
            r##"M"# " P"Heading""##,
            r#"P"Steps:""#,
            r#"M"  1. " P"First""#,
            r#"M"  2) " P"Second""#,
        ]
    );
}

#[test]
fn go_context_reads_names_and_imports() {
    let source = concat!(
        "package p\n\n",
        "import _ \"embed\"\n",
        "import . \"strings\"\n",
        "import (\n\tio2 \"io\"\n\t`raw/path`\n\t\"a\\x2fb\"\n\t\"bad\\400\"\n)\n\n",
        "const (\n\tA, B = 1, 2\n\tC = 3\n)\n\n",
        "var X, Y int\n\n",
        "var (\n\tZ int\n)\n\n",
        "func Map[T any](v T) T { return v }\n\n",
        "func (r *R) Method() {}\n\n",
        "type (\n\tT1 int\n\tT2 = T1\n)\n",
    );
    let ctx = go_context(source);
    assert_eq!(ctx.package.as_deref(), Some("p"));
    let imports: Vec<(Option<&str>, &str)> =
        ctx.imports.iter().map(|import| (import.name.as_deref(), import.path.as_str())).collect();
    assert_eq!(
        imports,
        [(Some("_"), "embed"), (Some("."), "strings"), (Some("io2"), "io"), (None, "raw/path"), (None, "a/b"),]
    );
    let declared_names: Vec<(usize, Vec<&str>)> = ctx
        .declared
        .iter()
        .map(|(&number, names)| (number.get(), names.iter().map(String::as_str).collect()))
        .collect();
    assert_eq!(
        declared_names,
        [
            (1, vec!["p"]),
            (12, vec!["A", "B", "C"]),
            (17, vec!["X", "Y"]),
            (19, vec!["Z"]),
            (23, vec!["Map"]),
            (25, vec!["Method"]),
            (27, vec!["T1", "T2"]),
        ]
    );
}

#[test]
fn unicode_classes_are_those_of_the_standard_library_of_go() {
    // go1.27.4 uses Unicode 17.0.0, which added `U+A7CE` (an uppercase letter), `U+16EA0` (a letter) and `U+10ED0`
    // (punctuation).
    let heading = |line: &str| format!("package p\n\n// Intro.\n//\n// {line}\n//\n// Body.\nfunc F() {{}}\n");
    assert_eq!(
        read_all(&heading("\u{a7ce}bc")),
        [
            (Scope::Paragraph, "Intro.".into()),
            (Scope::Heading(1), "\u{a7ce}bc".into()),
            (Scope::Paragraph, "Body.".into())
        ]
    );
    assert_eq!(read_all(&heading("Ab\u{16ea0}"))[1], (Scope::Heading(1), "Ab\u{16ea0}".into()));
    let doc_link = "package p\n\n// See \u{10ed0}[Name] now.\nfunc F() {}\n";
    assert_eq!(read_all(doc_link), [(Scope::Paragraph, "See \u{10ed0}`Name` now.".into())]);
    let not_punct = "package p\n\n// See x[Name] now.\nfunc F() {}\n";
    assert_eq!(read_all(not_punct), [(Scope::Paragraph, "See x[Name] now.".into())]);
}

#[test]
#[expect(clippy::let_underscore_must_use, reason = "a write to a String cannot fail")]
fn deep_nesting_returns() {
    // The parser of go1.27.4 has no nesting that recurses.
    // A list item contains paragraphs only, `[` opens no second level and `/*` does not nest.
    // So the reader needs no limit of nesting, and the deepest inputs of each shape return.
    let depth = 10_000;

    let brackets = format!("package p\n\n// {}x{}\nfunc F() {{}}\n", "[".repeat(depth), "]".repeat(depth));
    assert_eq!(read_all(&brackets).len(), 1);

    let mut items = String::from("package p\n\n// Items:\n//\n");
    for level in 0..depth {
        let _ = writeln!(items, "//  {}- item", " ".repeat(level % 8));
    }
    items.push_str("func F() {}\n");
    assert_eq!(read_doc_group(&items).lists.len(), 1);

    let quotes = format!("package p\n\n// {}\nfunc F() {{}}\n", "> ".repeat(depth));
    assert_eq!(read_all(&quotes).len(), 1);

    let block = format!("package p\n\n/* {} */\nfunc F() {{}}\n", "/* ".repeat(depth));
    assert_eq!(read_all(&block).len(), 1);

    // The source has 10,000 nested blocks, each with a comment, in a function with a doc comment.
    let mut nested_blocks = String::from("package p\n\n// F does.\nfunc F() {\n");
    for level in 0..depth {
        let _ = writeln!(nested_blocks, "{{ // level {level}");
    }
    nested_blocks.push_str(&"}\n".repeat(depth));
    nested_blocks.push_str("}\n");
    let comments = comments_of("a.go", &nested_blocks).unwrap_or_default();
    assert_eq!(comments.len(), depth + 1);
    assert_eq!(comments.iter().filter(|comment| comment.kind == CommentKind::Doc).count(), 1);
    let calls = format!("package p\n\n// G does.\nvar G = {}1{}\n", "f(".repeat(depth), ")".repeat(depth));
    assert_eq!(read_all(&calls), [(Scope::Paragraph, "`G` does.".into())]);
}
