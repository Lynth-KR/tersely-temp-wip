// SPDX-License-Identifier: MIT

use super::*;

use crate::parse::doc_comments::godoc;
use crate::parse::{Settings, parse_named};

fn parse_prose_and_exceptions(
    path: &str,
    text: &str,
) -> (Vec<String>, BTreeMap<LineNumber, crate::parse::ToolException>) {
    let parsed = parse_named(path, text, &Settings::defaults()).unwrap_or_default();
    (parsed.prose.units.into_iter().map(|unit| unit.text).collect(), parsed.exceptions)
}

fn line_numbers(numbers: &[usize]) -> Vec<LineNumber> {
    numbers.iter().copied().map(LineNumber::new).collect()
}

#[test]
fn an_iwyu_pragma_accepts_text_after_it_and_the_text_after_a_second_marker_is_its_reason() {
    // IWYU 0.24 accepts more tokens after a pragma (`MatchOneToken` in `iwyu_preprocessor.cc`).
    let text = "#include \"a.hpp\"  // IWYU pragma: keep for the variant type\n\
                    #include \"b.hpp\"  // IWYU pragma: keep // for the macros of b\n\
                    #include \"c.hpp\"  // IWYU pragma: keeper of c\n";
    let (prose, exceptions) = parse_prose_and_exceptions("a.cpp", text);
    assert_eq!(prose, ["for the variant type", "for the macros of b", "IWYU pragma: keeper of c"]);
    assert_eq!(exceptions.keys().copied().collect::<Vec<_>>(), line_numbers(&[1, 2]));
}

#[test]
fn a_row_matches_a_comment_by_the_kind_of_its_part() {
    // A script of a component of Svelte is JavaScript, so ESLint reads its directives.
    let text = "<script>\n// eslint-disable-next-line no-console\nconsole.log(1);\n</script>\n";
    let (prose, exceptions) = parse_prose_and_exceptions("App.svelte", text);
    assert_eq!(prose, Vec::<String>::new());
    assert!(exceptions.contains_key(&LineNumber::new(2)));
    // The settings of VS Code are JSON with comments, whatever the extension of their name.
    let text = "{\n  // #region Editor\n  \"a\": 1\n  // #endregion\n}\n";
    for path in ["a.jsonc", ".vscode/settings.json"] {
        assert_eq!(parse_prose_and_exceptions(path, text).0, Vec::<String>::new(), "{path}");
    }
}

#[test]
fn the_compiler_of_svelte_reads_its_directive_in_each_part_of_a_component() {
    // Svelte 5.61.1 reads `svelte-ignore` in the comment before a node of a script, and in a style.
    let text = "<script>\n  // svelte-ignore state_referenced_locally\n  let a = 1;\n</script>\n\
                    <style>\n  /* svelte-ignore css_unused_selector */\n  .a {}\n</style>\n\
                    <!-- svelte-ignore a11y_autofocus -->\n<input autofocus />\n";
    let (prose, exceptions) = parse_prose_and_exceptions("App.svelte", text);
    assert_eq!(prose, Vec::<String>::new());
    assert_eq!(exceptions.keys().copied().collect::<Vec<_>>(), line_numbers(&[2, 6, 9]));
    // A file of JavaScript is not a component, so the words are prose there.
    assert_eq!(
        parse_prose_and_exceptions("a.js", "// svelte-ignore state_referenced_locally\n").0,
        ["svelte-ignore state_referenced_locally"]
    );
}

#[test]
fn eslint_plugin_svelte_reads_the_directives_of_eslint_in_the_markup() {
    // eslint-plugin-svelte 3.24.1 (`comment-directive`) reads the directives of ESLint in comments of HTML.
    let text = "<!-- eslint-disable-next-line svelte/no-at-html-tags -- The text is trusted. -->\n{@html a}\n\
                    {@html b} <!-- eslint-disable-line svelte/no-at-html-tags -->\n\
                    <!-- eslint-disable svelte/valid-compile -->\n<!-- eslint-enable svelte/valid-compile -->\n";
    let (prose, exceptions) = parse_prose_and_exceptions("App.svelte", text);
    assert_eq!(prose, ["The text is trusted."]);
    assert_eq!(exceptions.keys().copied().collect::<Vec<_>>(), line_numbers(&[1, 3, 4]));
    // It reads a directive of one line only in a comment of one line.
    let text = "<!-- eslint-disable-next-line\n  svelte/no-at-html-tags -->\n{@html a}\n";
    assert!(parse_prose_and_exceptions("App.svelte", text).1.is_empty());
}

#[test]
fn the_tools_of_clang_and_gcc_read_their_directives_in_objective_c_and_iwyu_does_not() {
    // clang-format 21.1.0 (`Language: ObjC`) and clang-tidy 21.1.0 (`objc-*`) read Objective-C and Objective-C++.
    // IWYU 0.24 does not support Objective-C (its issue 47 is open).
    let text = "#import <Foundation/Foundation.h>\n// clang-format off\nint a; // NOLINT\n\
                    #include \"b.h\"  // IWYU pragma: keep\n";
    for path in ["a.m", "a.mm"] {
        let (prose, exceptions) = parse_prose_and_exceptions(path, text);
        assert_eq!(prose, ["IWYU pragma: keep"], "{path}");
        assert_eq!(exceptions.keys().copied().collect::<Vec<_>>(), line_numbers(&[2, 3]), "{path}");
    }
}

#[test]
fn each_row_names_the_identifiers_of_kinds_that_tersely_reads() {
    for entry in TABLE {
        for id in entry.languages.split(' ').filter(|id| !id.is_empty()) {
            assert!(FileKind::with_id(id).is_some(), "{} names {id}", entry.tool);
        }
    }
}

#[test]
fn source_position_does_not_require_a_particular_code_token() {
    let text = "x = 1  # isort: skip\n# isort: skip\n";
    let (prose, exceptions) = parse_prose_and_exceptions("a.py", text);
    assert_eq!(prose, ["isort: skip"]);
    assert_eq!(exceptions.keys().copied().collect::<Vec<_>>(), line_numbers(&[1]));

    let text = "// eslint-disable-next-line no-console\n";
    let (prose, exceptions) = parse_prose_and_exceptions("a.js", text);
    assert_eq!(prose, Vec::<String>::new());
    assert!(exceptions.contains_key(&LineNumber::FIRST));

    let text = "/* #cgo CFLAGS: -DTEST */\n";
    assert_eq!(parse_prose_and_exceptions("a.go", text).0, Vec::<String>::new());
}

#[test]
fn a_magic_comment_of_ruby_before_a_directive_of_the_file_header_belongs_to_the_header() {
    let read_prose = |text: &str| parse_prose_and_exceptions("a.rb", text).0;
    for header in [
        "# frozen_string_literal: true\n",
        "# frozen_string_literal: true\n\n",
        "#!/usr/bin/env ruby\n# encoding: utf-8\n# frozen_string_literal: true\n",
        "# Copyright notice.\n# frozen_string_literal: true\n",
    ] {
        let prose = read_prose(&format!("{header}# typed: strict\n\nclass A; end\n"));
        assert!(!prose.iter().any(|text| text.contains("typed")), "{header:?}: {prose:?}");
    }
    assert_eq!(read_prose("# frozen_string_literal: true\nx = 1\n# typed: strict\n"), ["typed: strict"]);
    assert_eq!(read_prose("x = 1 # Text.\n# typed: strict\n"), ["Text.", "typed: strict"]);
}

#[test]
fn go_directives_do_not_need_a_declaration_and_a_doc_comment_drops_them() {
    let (prose, exceptions) = parse_prose_and_exceptions(
        "linkname.go",
        concat!(
            "package runtime\n\n",
            "// used in tests\n",
            "//go:linkname extraMInUse\n",
            "//go:cgo_import_dynamic extra f \"lib.so\"\n",
            "// go:linkname remains prose.\n",
            "//lint:ignore SA1000 The old client requires it.\n",
            "func documented() {}\n",
            "var x = f() //gosec:disable G404\n",
            "var y = g() // #nosec G404\n",
        ),
    );
    let text = prose.join("\n");
    assert!(text.contains("used in tests"), "{prose:?}");
    assert!(text.contains("go:linkname remains prose."), "{prose:?}");
    // `go/doc` 1.27.4 drops each directive line from a doc comment, so the reason is not prose of `documented`.
    // The exception still retains its reason for `exception-reason`.
    assert!(!text.contains("The old client requires it."), "{prose:?}");
    assert!(!text.contains("extraMInUse") && !text.contains("cgo_import_dynamic"), "{prose:?}");
    assert_eq!(exceptions.keys().copied().collect::<Vec<_>>(), line_numbers(&[7, 9, 10]));
    assert!(exceptions[&LineNumber::new(7)].rest_of_comment.contains("The old client requires it."), "{exceptions:?}");
}

#[test]
fn a_go_suppression_requires_a_reason_although_the_row_of_go_ast_matches_more_text() {
    let text = "package a\n\nfunc f() {\n\t//nolint:govet // The old client requires it.\n\tg()\n\t//go:foo bar\n}\n";
    let (prose, exceptions) = parse_prose_and_exceptions("a.go", text);
    assert_eq!(prose, ["The old client requires it."]);
    assert_eq!(exceptions.keys().copied().collect::<Vec<_>>(), line_numbers(&[4]));
}

#[test]
fn a_suppression_inside_a_go_directive_requires_a_reason_and_its_line_contains_no_prose() {
    let text = "//file:noinspection GoUnusedFunction\n\npackage a\n\n//export Foo // cspell:disable-line\nfunc f() {\n\
                    \tg() //go:foo # pragma: no cover\n}\n";
    let (prose, exceptions) = parse_prose_and_exceptions("a.go", text);
    assert_eq!(prose, Vec::<String>::new());
    assert_eq!(exceptions.keys().copied().collect::<Vec<_>>(), line_numbers(&[1, 5, 7]));
}

#[test]
fn a_suppression_inside_a_directive_of_another_tool_requires_a_reason() {
    // Checkstyle accepts any text before `fallthrough`, so its row matches the whole comment.
    let text = "switch (a) {\n  case 1:\n    f();\n    //noinspection fallthrough\n  case 2:\n}\n";
    let (_, exceptions) = parse_prose_and_exceptions("A.java", text);
    assert_eq!(exceptions.keys().copied().collect::<Vec<_>>(), line_numbers(&[4]));
}

#[test]
fn a_code_span_after_a_suppression_is_a_part_of_its_reason() {
    let (_, exceptions) = parse_prose_and_exceptions("a.py", "x = 1  # noqa: E501 `foo` needs it.\n");
    assert_eq!(exceptions[&LineNumber::FIRST].rest_of_comment, "# `foo` needs it.");
}

/// The reader of Go doc comments ports `isDirective` of `go/ast`, and the table specifies the same spellings as a row.
/// Upstream also has two copies of `isDirective`, in `go/ast` and in `go/printer`.
#[test]
fn the_row_of_go_ast_matches_the_directives_that_the_port_of_go_ast_accepts() {
    let patterns: Vec<Regex> = TABLE
        .iter()
        .filter(|entry| entry.tool.starts_with("go/ast "))
        .map(|entry| crate::compile_regex(entry.pattern))
        .collect();
    assert_eq!(patterns.len(), 1);
    let directive_parts = ["a", "7", ":", " ", "Z", "-", "\u{e9}", "`x`", "line", "extern ", "export"];
    let mut comment_texts = vec![String::new()];
    let mut longest_texts = comment_texts.clone();
    for _ in 0..4 {
        longest_texts = longest_texts
            .iter()
            .flat_map(|text| directive_parts.map(|directive_part| format!("{text}{directive_part}")))
            .collect();
        comment_texts.extend_from_slice(&longest_texts);
    }
    for text in &comment_texts {
        let comment = format!("//{text}");
        assert_eq!(patterns[0].is_match(&mask_code_spans(&comment)), godoc::is_directive(text), "{comment:?}");
    }
}

#[test]
fn typescript_uses_the_scanner_prefix_and_retains_the_explanation() {
    let text = concat!(
        "// @ts-expect-error: The old client requires it.\n",
        "f();\n",
        "// @ts-expect-error - The wrapper needs it.\n",
        "g();\n",
        "// @ts-ignoreExtra words can follow.\n",
        "h();\n",
        "//// @ts-ignore is prose.\n",
    );
    let (prose, exceptions) = parse_prose_and_exceptions("a.ts", text);
    assert_eq!(
        prose,
        // The comment marker of TypeScript is `//`, so the next `//` is text.
        ["The old client requires it.", "The wrapper needs it.", "Extra words can follow.", "// @ts-ignore is prose."]
    );
    assert_eq!(exceptions.keys().copied().collect::<Vec<_>>(), line_numbers(&[1, 3, 5]));
}

#[test]
fn options_require_a_reason_only_when_they_disable_a_check() {
    let text = concat!(
        "# pyright: reportMissingImports=none\n",
        "# pyright: reportUnusedVariable=false, reportMissingImports=error\n",
        "# pyright: reportMissingImports=information\n",
        "# pyright: reportMissingImports=\"none\"\n",
    );
    let parsed = parse_named("a.py", text, &Settings::defaults()).unwrap_or_default();
    // A value in quotation marks is not a form of Pyright, so the reader retains the fourth line for the judgments.
    assert_eq!(parsed.tool_directive_lines.iter().copied().collect::<Vec<_>>(), line_numbers(&[1, 2, 3]));
    assert_eq!(parsed.exceptions.keys().copied().collect::<Vec<_>>(), line_numbers(&[1, 2]));

    let text = concat!(
        "-- luacheck: globals x, ignore 212 (The callback needs the argument.)\n",
        "-- luacheck: push ignore 111\n",
        "-- luacheck: push globals x\n",
        "-- luacheck: pop\n",
        "-- luacheck: ignored 212\n",
    );
    let (prose, exceptions) = parse_prose_and_exceptions("a.lua", text);
    assert_eq!(prose, ["(The callback needs the argument.)", "luacheck: ignored 212"]);
    assert_eq!(exceptions.keys().copied().collect::<Vec<_>>(), line_numbers(&[1, 2]));
}

#[test]
fn psalm_reads_its_suppression_only_in_a_docblock() {
    assert_eq!(
        parse_prose_and_exceptions("a.php", "<?php\n/** @psalm-suppress InvalidArgument The stub is wrong. */\nf();\n")
            .0,
        ["The stub is wrong."]
    );
    // Psalm recognizes a PHP docblock even when `[doc-formats]` disables PHPDoc (`php = "none"`).
    let no_phpdoc = crate::parse::DocFormatByLanguage::of(&[("php", "none")]);
    let settings = Settings { formats: &no_phpdoc, ..Settings::defaults() };
    let parsed_single =
        parse_named("a.php", "<?php\n/** @psalm-suppress InvalidArgument The stub is wrong. */\nf();\n", &settings)
            .unwrap_or_default();
    assert_eq!(parsed_single.prose.units.into_iter().map(|unit| unit.text).collect::<Vec<_>>(), ["The stub is wrong."]);
    assert!(parsed_single.exceptions.contains_key(&LineNumber::new(2)));
    let parsed_multi = parse_named(
        "a.php",
        "<?php\n/**\n * @psalm-suppress InvalidArgument The stub is wrong.\n */\nf();\n",
        &settings,
    )
    .unwrap_or_default();
    assert_eq!(parsed_multi.prose.units.into_iter().map(|unit| unit.text).collect::<Vec<_>>(), ["The stub is wrong."]);
    assert!(parsed_multi.exceptions.contains_key(&LineNumber::new(3)));
    for non_docblock in [
        "<?php\n/* @psalm-suppress InvalidArgument The stub is wrong. */\nf();\n",
        "<?php\n/*** @psalm-suppress InvalidArgument The stub is wrong. */\nf();\n",
    ] {
        let parsed = parse_named("a.php", non_docblock, &settings).unwrap_or_default();
        assert!(parsed.exceptions.is_empty(), "{non_docblock}");
    }
    assert_eq!(
        parse_prose_and_exceptions("a.php", "<?php\n// @psalm-suppress InvalidArgument The stub is wrong.\nf();\n").0,
        ["@psalm-suppress InvalidArgument The stub is wrong."]
    );
    // PHPStan and PHP_CodeSniffer read every comment.
    assert_eq!(
        parse_prose_and_exceptions("a.php", "<?php\nf(); // @phpstan-ignore-line : The call is safe.\n").0,
        ["The call is safe."]
    );
    assert_eq!(
        parse_prose_and_exceptions("a.php", "<?php\nf(); # phpcs:ignore -- The call is safe.\n").0,
        ["The call is safe."]
    );
}

#[test]
fn fallthrough_markers_follow_the_language_and_tool_spelling() {
    let case = |marker: &str| format!("switch (a) {{\n  case 1:\n    f();\n    {marker}\n  case 2:\n    g();\n}}\n");
    assert_eq!(parse_prose_and_exceptions("a.js", &case("// falls through")).0, Vec::<String>::new());
    assert_eq!(parse_prose_and_exceptions("a.tsx", &case("/* Falls Through */")).0, Vec::<String>::new());
    assert_eq!(parse_prose_and_exceptions("a.js", &case("// falls-through")).0, ["falls-through"]);
    assert_eq!(parse_prose_and_exceptions("a.java", &case("/* fall through */")).0, Vec::<String>::new());
    assert_eq!(parse_prose_and_exceptions("a.java", &case("// Fall Through")).0, ["Fall Through"]);
    assert_eq!(parse_prose_and_exceptions("a.py", "# falls through\n").0, ["falls through"]);
}

#[test]
fn eslint_reads_a_fallthrough_comment_only_at_the_end_of_a_case() {
    // `getFallthroughComment` of ESLint 9.39.1 reads the last comment before the next case.
    let text = "switch (a) {\n  case 1:\n    f();\n    // The next case adds the rest.\n    // falls through\n  default:\n    g();\n}\n";
    assert_eq!(parse_prose_and_exceptions("a.ts", text).0, ["The next case adds the rest."]);
    // If a comment follows the fallthrough marker, the marker is no longer the last comment.
    let text =
        "switch (a) {\n  case 1:\n    f();\n    // falls through\n    // The next case adds the rest.\n  case 2:\n}\n";
    assert_eq!(parse_prose_and_exceptions("a.js", text).0, ["falls through\nThe next case adds the rest."]);
    // It also reads the last comment in the only block of a case.
    let text = "switch (a) {\n  case 1: {\n    f();\n    // falls through\n  }\n  case 2:\n}\n";
    assert_eq!(parse_prose_and_exceptions("a.js", text).0, Vec::<String>::new());
    // A block among other statements of a case is not such a place.
    let text = "switch (a) {\n  case 1:\n    f();\n    {\n      // falls through\n    }\n    g();\n  case 2:\n}\n";
    assert_eq!(parse_prose_and_exceptions("a.js", text).0, ["falls through"]);
    // Elsewhere the words are prose, also in a script of a component of Svelte.
    let text = "// Fall through to the dot-handling below.\nf();\n";
    assert_eq!(parse_prose_and_exceptions("a.js", text).0, ["Fall through to the dot-handling below."]);
    let text = "<script>\n  // A paste of one cell falls through to the default behavior.\n  f();\n</script>\n";
    assert_eq!(
        parse_prose_and_exceptions("App.svelte", text).0,
        ["A paste of one cell falls through to the default behavior."]
    );
    let text =
        "<script>\n  switch (a) {\n    case 1:\n      f();\n      // falls through\n    case 2:\n  }\n</script>\n";
    assert_eq!(parse_prose_and_exceptions("App.svelte", text).0, Vec::<String>::new());
}

#[test]
fn checkstyle_reads_a_fallthrough_comment_only_on_the_last_line_before_a_case() {
    let text = "switch (a) {\n  case 1:\n    f(); // fall through\n  default:\n    g();\n}\n";
    assert_eq!(parse_prose_and_exceptions("A.java", text).0, Vec::<String>::new());
    let text =
        "switch (a) {\n  case 1:\n    f();\n    // The next case adds the rest.\n    // fall through\n  case 2:\n}\n";
    assert_eq!(parse_prose_and_exceptions("A.java", text).0, ["The next case adds the rest."]);
    // The `}` is on the last line before the case.
    let text = "switch (a) {\n  case 1: {\n    f();\n    // fall through\n  }\n  case 2:\n}\n";
    assert_eq!(parse_prose_and_exceptions("A.java", text).0, ["fall through"]);
    let text =
        "switch (a) {\n  case 1 -> f();\n  // The other values fall through to the default.\n  default -> g();\n}\n";
    assert_eq!(parse_prose_and_exceptions("A.java", text).0, ["The other values fall through to the default."]);
    let text = "switch (a) {\n  case 1:\n    f();\n    /* The blank keys fall through\n     * to the lookup. */\n  case 2:\n}\n";
    assert_eq!(parse_prose_and_exceptions("A.java", text).0, ["The blank keys fall through\nto the lookup."]);
    let text = "// The blank keys fall through to the lookup.\nf();\n";
    assert_eq!(parse_prose_and_exceptions("A.java", text).0, ["The blank keys fall through to the lookup."]);
}

#[test]
fn a_local_variables_list_is_the_list_that_emacs_reads() {
    let bounds = |start_line, start_offset, end_line, end_offset| {
        Some(LocalVariablesBounds { start: Place::on(start_line, start_offset), end: Place::on(end_line, end_offset) })
    };
    // The example of the manual of Emacs 30.1 has blanks between `End:` and the suffix.
    let manual = "int x;\n/* Local Variables:  */\n/* mode: c           */\n/* End:              */\n";
    assert_eq!(local_variables(manual), bounds(2, 3, 4, 3));
    let (prose, _) = parse_prose_and_exceptions("a.c", manual);
    assert!(!prose.iter().any(|unit| unit.contains("Local Variables:") || unit.contains("End:")), "{prose:?}");
    assert_eq!(local_variables("x = 1\n# local variables:\n# end:\n"), bounds(2, 2, 3, 2));
    assert_eq!(local_variables("# Local Variables:\n# End:\n\u{c}\nx = 1\n"), None);
    assert_eq!(local_variables("# Local Variables:\n# mode: python\n"), None);
    // The limit counts characters, so 2,000 characters of three bytes each are inside it.
    let wide = format!("# Local Variables:\n# End:\n# {}\n", "\u{ac00}".repeat(2000));
    assert_eq!(local_variables(&wide), bounds(1, 2, 2, 2));
    // The `Local Variables:` marker can start 3000 characters before the end of the file, and no earlier.
    let at_limit = format!("# Local Variables:\n# End:\n{}\n", "a".repeat(2975));
    assert_eq!(local_variables(&at_limit), bounds(1, 2, 2, 2));
    let past_limit = format!("# Local Variables:\n# End:\n{}\n", "a".repeat(2976));
    assert_eq!(local_variables(&past_limit), None);
    // For this limit, a CRLF is one character.
    let crlf = format!("# Local Variables:\r\n# End:\r\n{}\r\n", "a".repeat(2975));
    assert_eq!(local_variables(&crlf), bounds(1, 2, 2, 2));
}

#[test]
fn every_entry_accepts_and_rejects_its_examples() {
    let mut failures = Vec::new();
    for (id, entry) in TABLE.iter().enumerate() {
        if !candidate_ids(entry.good).any(|candidate| candidate == id)
            || compiled_pattern(id).captures(entry.good).and_then(|matched| matched.name("directive")).is_none()
        {
            failures.push(format!("{} rejects {}", entry.tool, entry.good));
        }
        if compiled_pattern(id).is_match(entry.bad) {
            failures.push(format!("{} accepts {}", entry.tool, entry.bad));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn an_exception_in_a_code_example_requires_no_reason() {
    let text =
        "/**\n * Runs it.\n *\n * ```\n * int x = 0;  // NOLINT(foo)\n * ```\n */\nvoid f();\nint y;  // NOLINT(foo)\n";
    let parsed = parse_named("a.cpp", text, &Settings::defaults()).unwrap_or_default();
    assert_eq!(parsed.tool_directive_lines.iter().copied().collect::<Vec<_>>(), line_numbers(&[9]));
    assert_eq!(parsed.exceptions.keys().copied().collect::<Vec<_>>(), line_numbers(&[9]));
}
