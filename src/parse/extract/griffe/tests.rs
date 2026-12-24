// SPDX-License-Identifier: MIT
use std::fmt::Write as _;

use crate::parse::comments_with_named;
use crate::parse::doc_comments::docstring::Style;
use crate::parse::extract::CommentKind;

/// Writes the number of the first line of each docstring that the styles of mkdocstrings extract.
/// `TERSELY_DUMP_FILES` names a file with one path on each line.
/// `TERSELY_DUMP_OUT` names the file to write.
#[test]
#[ignore = "a harness that lists the docstrings of many files"]
fn dump_docstrings() -> Result<(), Box<dyn std::error::Error>> {
    let list = std::fs::read_to_string(std::env::var("TERSELY_DUMP_FILES")?)?;
    let mut out = String::new();
    for path in list.lines().filter(|line| !line.is_empty()) {
        let text = std::fs::read_to_string(path)?;
        for comment in comments_with_named(path, &text, Some(Style::MkdocstringsGoogle)).unwrap_or_default() {
            if comment.kind == CommentKind::Doc && comment.form.is_docstring() {
                writeln!(out, "{path}\t{}", comment.lines[0].number)?;
            }
        }
    }
    std::fs::write(std::env::var("TERSELY_DUMP_OUT")?, out)?;
    Ok(())
}

/// Returns the number of the first line of each docstring that the styles of mkdocstrings extract from `source`.
fn lines(source: &str) -> Vec<usize> {
    comments_with_named("a.py", source, Some(Style::MkdocstringsGoogle))
        .unwrap_or_default()
        .iter()
        .filter(|comment| comment.kind == CommentKind::Doc && comment.form.is_docstring())
        .map(|comment| comment.lines[0].number.get())
        .collect()
}

// The expected lines are those that Griffe 2.4.1 attaches to an object for the same source (`griffe.visit`).

#[test]
fn a_module_a_class_and_a_function_take_their_first_string() {
    assert_eq!(
        lines("\"\"\"M.\"\"\"\nclass C:\n    \"\"\"C.\"\"\"\n    def f(self):\n        \"\"\"F.\"\"\"\n"),
        [1, 3, 5]
    );
}

#[test]
fn a_string_after_an_assignment_in_a_module_or_a_class_documents_it() {
    assert_eq!(
        lines("a = 1\n\"\"\"A.\"\"\"\nb: int = 2\n\"\"\"B.\"\"\"\nclass C:\n    c = 3\n    \"\"\"C.\"\"\"\n"),
        [2, 4, 7]
    );
}

#[test]
fn init_documents_an_attribute_of_self_and_nothing_else() {
    let source = "class C:\n    def __init__(self):\n        self.a = 1\n        \"\"\"A.\"\"\"\n        self.a.b = 2\n        \"\"\"No.\"\"\"\n        x = 3\n        \"\"\"No local.\"\"\"\n";
    assert_eq!(lines(source), [4]);
    assert_eq!(lines("class C:\n    def g(self):\n        self.a = 1\n        \"\"\"No.\"\"\"\n"), Vec::<usize>::new());
}

#[test]
fn the_visitor_does_not_walk_into_a_function_other_than_init() {
    assert_eq!(
        lines("def f():\n    \"\"\"F.\"\"\"\n    def g():\n        \"\"\"G.\"\"\"\n    x = 1\n    \"\"\"No.\"\"\"\n"),
        [2]
    );
}

#[test]
fn a_tuple_or_a_subscript_target_documents_nothing() {
    let source = "(a) = 1\n\"\"\"Paren.\"\"\"\na, b = 1, 2\n\"\"\"No tuple.\"\"\"\nv[0] = 1\n\"\"\"No subscript.\"\"\"\na = b = 1\n\"\"\"Chain.\"\"\"\n";
    assert_eq!(lines(source), [2, 8]);
}

#[test]
fn a_type_statement_takes_the_string_after_it() {
    assert_eq!(lines("type T = int\n\"\"\"T.\"\"\"\n"), [2]);
}

#[test]
fn the_string_that_follows_a_block_can_open_the_next_block() {
    assert_eq!(lines("if X:\n    a = 1\nelse:\n    \"\"\"Else first.\"\"\"\n"), [4]);
    assert_eq!(lines("try:\n    a = 1\nfinally:\n    \"\"\"Final first.\"\"\"\n"), [4]);
}

#[test]
fn compound_statements_hold_docstrings_of_variables() {
    let try_source = "try:\n    a = 1\n    \"\"\"A.\"\"\"\nexcept E:\n    b = 1\n    \"\"\"B.\"\"\"\nfinally:\n    c = 1\n    \"\"\"C.\"\"\"\n";
    assert_eq!(lines(try_source), [3, 6, 9]);
    let loops = "for i in x:\n    a = 1\n    \"\"\"A.\"\"\"\nwhile y:\n    b = 1\n    \"\"\"B.\"\"\"\nwith z:\n    c = 1\n    \"\"\"C.\"\"\"\n";
    assert_eq!(lines(loops), [3, 6, 9]);
}

#[test]
fn an_overload_and_a_setter_have_docstrings() {
    let overload = "from typing import overload\n@overload\ndef f(x: int) -> int:\n    \"\"\"O.\"\"\"\ndef f(x):\n    \"\"\"F.\"\"\"\n";
    assert_eq!(lines(overload), [4, 6]);
    let setter = "class C:\n    @property\n    def p(self):\n        \"\"\"Get.\"\"\"\n    @p.setter\n    def p(self, v):\n        \"\"\"Set.\"\"\"\n";
    assert_eq!(lines(setter), [4, 7]);
}

#[test]
fn an_f_string_or_bytes_is_no_docstring_and_joined_strings_are_one() {
    let source = "def f():\n    f\"\"\"No f.\"\"\"\ndef g():\n    b\"\"\"No b.\"\"\"\ndef h():\n    \"a\" \"b\"\n";
    assert_eq!(lines(source), [6]);
}

#[test]
fn a_comment_of_hash_colon_documents_nothing() {
    let comments = comments_with_named("a.py", "#: Doc.\nx = 1\n", Some(Style::MkdocstringsGoogle)).unwrap_or_default();
    assert!(comments.iter().all(|comment| comment.kind != CommentKind::Doc && comment.syntax_opener() == "#"));
}

#[test]
fn a_name_in_an_if_or_an_except_block_keeps_its_first_docstring() {
    let source = "x = 1\n\"\"\"First.\"\"\"\nif C:\n    x = 2\n    \"\"\"Second.\"\"\"\ntry:\n    import y\nexcept E:\n    y = None\n    \"\"\"No.\"\"\"\n";
    assert_eq!(lines(source), [2]);
}
