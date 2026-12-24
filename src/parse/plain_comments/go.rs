// SPDX-License-Identifier: MIT
//! This module finds the expected output of each example function of a Go test file, and identifies a generated file.
//!
//! `go test` compares the comment lines of that output with the standard output of the example, byte for byte.
//! So those lines are data of a test and contain no prose, and a fix of their text breaks the test.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::sync::LazyLock;

use regex::Regex;

use crate::parse::extract::Comment;
use crate::parse::ir::map::Place;
use crate::text::position::{ByteInLine, LineNumber};

/// This is `outputPrefix` of `go/doc/example.go`, with the class `[[:space:]]` spelled as its characters.
static OUTPUT_PREFIX_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::compile_regex(r"(?i)\A[ \t\n\x0b\x0c\r]*(?:unordered )?output:"));

/// This is the test `unicode.IsLower` of `isTest` in `go/doc/example.go`.
static LOWERCASE_LETTER_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"\A\p{Ll}\z"));

/// Reports whether `name` is the name of a test of kind `prefix`, such as `Example` in `ExampleClient`.
/// This follows `isTest` in `go/doc/example.go`.
fn is_test(name: &str, prefix: &str) -> bool {
    name.strip_prefix(prefix).is_some_and(|rest| {
        rest.chars().next().is_none_or(|ch| !LOWERCASE_LETTER_RE.is_match(ch.encode_utf8(&mut [0; 4])))
    })
}

/// Returns the line number range of the body of each example function in the Go source `text`.
/// `Examples` in `go/doc/example.go` accepts a function, not a method, with a body, no parameter and no result.
/// The name of that function must be one that `isTest` accepts for `Example`.
fn example_body_ranges(text: &str) -> Vec<Range<LineNumber>> {
    let mut parser = tree_sitter::Parser::new();
    if parser.set_language(&tree_sitter_go::LANGUAGE.into()).is_err() {
        return Vec::new();
    }
    let Some(tree) = parser.parse(text, None) else {
        return Vec::new();
    };
    let root = tree.root_node();
    let mut cursor = root.walk();
    let mut bodies = Vec::new();
    for declaration in root.children(&mut cursor).filter(|node| node.kind() == "function_declaration") {
        let name = declaration.child_by_field_name("name").and_then(|node| text.get(node.byte_range()));
        let has_no_children =
            |field: &str| declaration.child_by_field_name(field).is_none_or(|node| node.named_child_count() == 0);
        if let (Some(name), Some(body)) = (name, declaration.child_by_field_name("body"))
            && is_test(name, "Example")
            && has_no_children("parameters")
            && has_no_children("result")
        {
            let open = LineNumber::of_index(body.start_position().row);
            let close = LineNumber::of_index(body.end_position().row);
            // A comment on the line of the closing brace follows the body, except in a body of one line.
            bodies.push(open..close.max(open.next()));
        }
    }
    bodies
}

/// Returns the source place of the `package` keyword of the Go source `text`.
fn package_start(text: &str) -> Option<Place> {
    let mut parser = tree_sitter::Parser::new();
    parser.set_language(&tree_sitter_go::LANGUAGE.into()).ok()?;
    let tree = parser.parse(text, None)?;
    let root = tree.root_node();
    let mut cursor = root.walk();
    let clause = root.children(&mut cursor).find(|node| node.kind() == "package_clause")?;
    let position = clause.start_position();
    Some(Place::new(LineNumber::of_index(position.row), ByteInLine::new(position.column)))
}

/// Reports whether `line`, one line of the text of a comment, is the line that marks a generated file.
/// `generator` of `go/ast/ast.go` (go1.27.4), which `IsGenerated` calls, splits each comment at its line feeds.
/// It matches a line that starts with `// Code generated ` and ends with ` DO NOT EDIT.`.
/// That is the regular expression of `go help generate`.
/// The text of a comment has no carriage return, because the scanner of Go drops it.
fn is_generated_line(line: &str) -> bool {
    let line = line.replace('\r', "");
    line.strip_prefix("// Code generated ").is_some_and(|rest| rest.ends_with(" DO NOT EDIT."))
}

/// Reports whether the Go source `text` is a generated file, as `ast.IsGenerated` of go1.27.4 does.
/// `go help generate` (the page of `cmd/go`, which `go/ast.IsGenerated` cites as <https://go.dev/s/generatedcode>)
/// instructs a generated file to have a line that matches `^// Code generated .* DO NOT EDIT\.$`.
/// The line is for humans and for machine tools alike.
/// The page asks for the line before the first text that is not a comment.
/// `generator` of `go/ast/ast.go` reads each comment that starts before the `package` keyword
/// (`comment.Pos() > file.Package` ends the search), whatever kind of comment it is.
/// A line of that form after the package clause marks no generated file.
/// The comments of a generated file are the output of its generator, so an author cannot fix them there.
pub(crate) fn is_generated(text: &str, comments: &[Comment]) -> bool {
    // A line that `is_generated_line` accepts contains `// Code generated `, unless a carriage return splits that text.
    // So a file without that text skips the parse of `package_start`.
    if !text.contains("// Code generated ") {
        return false;
    }
    let Some(package_place) = package_start(text) else {
        return false;
    };
    comments.iter().any(|comment| {
        comment.lines.first().is_some_and(|first_line| Place::new(first_line.number, first_line.start) < package_place)
            && comment.lines.iter().any(|comment_line| is_generated_line(&comment_line.text_with_syntax))
    })
}

/// This struct is a comment line as `go/ast` reads it.
struct GoCommentLine {
    follows_code: bool,
    /// This is the text of the line without the openers `//` and `/*` and the closer `*/`.
    text: String,
}

/// Returns each comment line of `comments` by its number.
/// When two comments share a line, the first one decides whether the line follows code.
fn comment_line_by_number(comments: &[Comment]) -> BTreeMap<LineNumber, GoCommentLine> {
    let mut lines = BTreeMap::new();
    for comment in comments {
        let is_block = comment.form.is_c_block();
        let last_index = comment.lines.len().saturating_sub(1);
        for (index, comment_line) in comment.lines.iter().enumerate() {
            let mut text = comment_line.text_with_syntax.as_str();
            if is_block {
                if index == 0 {
                    text = text.strip_prefix("/*").unwrap_or(text);
                }
                if index == last_index {
                    text = text.strip_suffix("*/").unwrap_or(text);
                }
            } else {
                text = text.strip_prefix("//").unwrap_or(text);
            }
            let follows_code = comment.follows_code && index == 0;
            lines.entry(comment_line.number).or_insert(GoCommentLine { follows_code, text: text.to_string() });
        }
    }
    lines
}

/// Returns the number of each comment line that contains the expected output of an example function of a Go test file.
/// `Examples` in `go/doc/example.go` selects the last comment group in the body of an example function.
/// The text of that group is the output when the text starts with `Output:` or `Unordered output:`, in any case.
/// `lastComment` selects the group, and `exampleOutput` tests the start of its text.
/// A comment group is a run of adjacent comment lines (`consumeCommentGroup` in `go/parser`).
/// A comment after code on its line is a group of its own, and it is never the output.
pub(crate) fn example_output_numbers(path: &str, text: &str, comments: &[Comment]) -> BTreeSet<LineNumber> {
    let mut output_numbers = BTreeSet::new();
    if !path.ends_with("_test.go") {
        return output_numbers;
    }
    let lines = comment_line_by_number(comments);
    for body_range in example_body_ranges(text) {
        let mut group: Vec<LineNumber> = Vec::new();
        let mut previous_followed_code = true;
        for (&number, line) in lines.range(body_range) {
            if line.follows_code || previous_followed_code || group.last().is_some_and(|&last| last.next() != number) {
                group.clear();
            }
            group.push(number);
            previous_followed_code = line.follows_code;
        }
        let first_nonblank =
            group.iter().filter_map(|number| lines.get(number)).find(|line| !line.text.trim().is_empty());
        if let Some(first_nonblank) = first_nonblank
            && !first_nonblank.follows_code
            && OUTPUT_PREFIX_RE.is_match(&first_nonblank.text)
        {
            output_numbers.extend(group);
        }
    }
    output_numbers
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::comments_of;

    fn output_numbers(text: &str) -> Vec<usize> {
        let comments = comments_of("a_test.go", text).unwrap_or_default();
        example_output_numbers("a_test.go", text, &comments).into_iter().map(LineNumber::get).collect()
    }

    fn is_generated_go_file(path: &str, text: &str) -> bool {
        let is_go = crate::parse::FileKind::from_name(path).and_then(crate::parse::FileKind::language)
            == Some(crate::parse::Language::Go);
        let comments = comments_of(path, text).unwrap_or_default();
        is_go && is_generated(text, &comments)
    }

    #[test]
    fn a_file_with_the_marker_line_before_the_package_clause_is_generated() {
        // `generator` of `go/ast/ast.go` accepts the marker on any line of a comment before the package clause.
        let before = "// Code generated by x. DO NOT EDIT.\n\n// Package p.\npackage p\n";
        assert!(is_generated_go_file("a.go", before));
        assert!(is_generated_go_file("a.go", "// Package p.\n// Code generated by x. DO NOT EDIT.\npackage p\n"));
        assert!(is_generated_go_file("a.go", "/*\nText.\n// Code generated by x. DO NOT EDIT.\n*/\npackage p\n"));
        assert!(is_generated_go_file("a.go", "// Code generated by x. DO NOT EDIT.\r\npackage p\r\n"));
        assert!(!is_generated_go_file("a.go", "package p\n\n// Code generated by x. DO NOT EDIT.\nfunc F() {}\n"));
        assert!(!is_generated_go_file("a.rs", before));
    }

    #[test]
    fn a_line_with_another_form_marks_no_generated_file() {
        // `generator` needs the prefix `// Code generated ` and the suffix ` DO NOT EDIT.` on the line, exactly.
        for line in [
            "// Code generated DO NOT EDIT.",
            "// Code generated by x. DO NOT EDIT",
            "// Code generated by x. DO NOT EDIT. ",
            "// Code generated by x. do not edit.",
            "//Code generated by x. DO NOT EDIT.",
            "//  Code generated by x. DO NOT EDIT.",
            "// code generated by x. DO NOT EDIT.",
            "/* Code generated by x. DO NOT EDIT. */",
        ] {
            assert!(!is_generated_go_file("a.go", &format!("{line}\npackage p\n")), "{line}");
        }
        assert!(is_generated_go_file("a.go", "// Code generated by x.  DO NOT EDIT.\npackage p\n"));
    }

    #[test]
    fn the_output_comment_of_an_example_is_code_in_any_case() {
        // `outputPrefix` of `go/doc/example.go` is `(?i)^[[:space:]]*(unordered )?output:`.
        for first in ["Output:", "output:", "Unordered output:", "unordered Output:", "OUTPUT: x"] {
            let text = format!("func ExampleF() {{\n\tf()\n\t// {first}\n\t// one\n\t// two\n}}\n");
            assert_eq!(output_numbers(&text), [3, 4, 5], "{first}");
        }
    }

    #[test]
    fn only_the_last_comment_of_an_example_body_is_its_output() {
        // `exampleOutput` reads `lastComment`, and it accepts the group when its text starts with the prefix.
        let before = "func ExampleF() {\n\t// Output:\n\t// one\n\tf()\n\t// A note.\n}\n";
        assert_eq!(output_numbers(before), Vec::<usize>::new());
        let note = "func ExampleF() {\n\t// A note.\n\t// Output:\n\t// one\n}\n";
        assert_eq!(output_numbers(note), Vec::<usize>::new());
        let trailing = "func ExampleF() {\n\tf() // Output: x\n}\n";
        assert_eq!(output_numbers(trailing), Vec::<usize>::new());
        let separate = "func ExampleF() {\n\t// Output:\n\t// one\n\n\t// two\n}\n";
        assert_eq!(output_numbers(separate), Vec::<usize>::new());
    }

    #[test]
    fn a_comment_outside_an_example_function_is_no_output() {
        for header in ["func TestF(t *testing.T)", "func Example_f(x int)", "func (T) ExampleF()", "func Examplef()"] {
            let text = format!("{header} {{\n\t// Output:\n\t// one\n}}\n");
            assert_eq!(output_numbers(&text), Vec::<usize>::new());
        }
        for header in ["func Example()", "func Example_f()", "func ExampleF_g()", "func ExampleF2()"] {
            let text = format!("{header} {{\n\t// Output:\n\t// one\n}}\n");
            assert_eq!(output_numbers(&text), [2, 3], "{header}");
        }
    }

    #[test]
    fn a_block_comment_can_contain_the_output_and_a_non_test_file_has_none() {
        let text = "func ExampleF() {\n\tf()\n\t/*\n\tOutput:\n\tone\n\t*/\n}\n";
        assert_eq!(output_numbers(text), [3, 4, 5, 6]);
        let comments = comments_of("a.go", text).unwrap_or_default();
        assert!(example_output_numbers("a.go", text, &comments).is_empty());
    }
}
