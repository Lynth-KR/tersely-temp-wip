// SPDX-License-Identifier: MIT
use super::*;
use crate::parse::comments_of;
use crate::parse::extract::CommentKind;

/// Returns the text and character origins of the first docstring in the Python source `text`.
fn docstring_text_and_chars(text: &str) -> (String, Vec<ValueChar>) {
    let comments = comments_of("a.py", text).unwrap_or_default();
    let Some(docstring) =
        comments.iter().find(|comment| comment.kind == CommentKind::Doc && comment.form.is_docstring())
    else {
        return (String::from("no docstring"), Vec::new());
    };
    let value = docstring_value(docstring);
    (value.iter().map(|item| item.ch).collect(), value)
}

// The expected values match `ast.parse` for the docstring in Python 3.15.2.
// A surrogate becomes U+FFFD, because it is not a `char`.
#[test]
fn the_value_matches_python_literal_decoding() {
    let cases: &[(&str, &str)] = &[
        ("def f():\n    \"\"\"a tab.\\tThen\"\"\"\n", "a tab.\tThen"),
        ("def f():\n    \"\"\"join it.\\\n This line\"\"\"\n", "join it. This line"),
        ("def f():\n    \"\"\"the \\N{BULLET} list\"\"\"\n", "the \u{2022} list"),
        ("(\"This is two parts. \"\n \"Python joins them.\")\n", "This is two parts. Python joins them."),
        ("def f():\n    \"\"\"a \\d and \\_ and \\ \"\"\"\n", "a \\d and \\_ and \\ "),
        ("def f():\n    \"\"\"\\\\ \\' \\\" \\\\n\"\"\"\n", "\\ ' \" \\n"),
        ("def f():\n    \"\"\"\\x41 \\101 \\0 \\12 \\777\"\"\"\n", "A A \u{0} \n \u{1ff}"),
        ("def f():\n    \"\"\"\\u00e9 \\U0001F600 \\u0041\"\"\"\n", "\u{e9} \u{1f600} A"),
        ("def f():\n    r\"\"\"a\\tb \\N{BULLET} \\\n c\"\"\"\n", "a\\tb \\N{BULLET} \\\n c"),
        ("(\"a\\tb \" r\"c\\td\" \"e\\tf\")\n", "a\tb c\\tde\tf"),
        ("def f():\n    \"\"\"a\\ab\\bc\\fd\\ne\\rf\\vg\"\"\"\n", "a\u{7}b\u{8}c\u{c}d\ne\rf\u{b}g"),
        (
            "def f():\n    \"\"\"\\N{bullet} \\N{NBSP} \\N{CJK UNIFIED IDEOGRAPH-4E00} \\N{HANGUL SYLLABLE GAG} \\N{LATIN CAPITAL LETTER GHA}\"\"\"\n",
            "\u{2022} \u{a0} \u{4e00} \u{ac01} \u{1a2}",
        ),
        ("def f():\n    \"\"\"\\ud83d\\ude00\"\"\"\n", "\u{fffd}\u{fffd}"),
        ("(\n    \"one \"  # a comment\n    \\\n    \"two \"\n\n    'three'\n)\n", "one two three"),
        ("def f():\n    '''it's \\'' and \"\"'''\n", "it's '' and \"\""),
        ("def f():\n    \"\"\"a\r\n    b\"\"\"\n", "a\n    b"),
        ("def f():\n    \"\"\"a\rb\"\"\"\n", "a\nb"),
        (
            "def f():\n    \"\"\"First\n    line \\t two\n\n    \\N{BULLET} three.\"\"\"\n",
            "First\n    line \t two\n\n    \u{2022} three.",
        ),
    ];
    for (source, expected) in cases {
        assert_eq!(docstring_text_and_chars(source).0, *expected, "{source:?}");
    }
}

#[test]
fn an_escape_retains_its_source_bytes() {
    let (text, value) = docstring_text_and_chars("def f():\n    \"\"\"a\\tb \\N{BULLET}\"\"\"\n");
    assert_eq!(text, "a\tb \u{2022}");
    // The line is `    """a\tb \N{BULLET}"""`, and the text starts after the quotation marks, at byte 7.
    let origins: Vec<(usize, usize, usize)> =
        value.iter().map(|item| (item.line.get(), item.start.get(), item.end.get())).collect();
    assert_eq!(origins, [(2, 7, 8), (2, 8, 10), (2, 10, 11), (2, 11, 12), (2, 12, 22)]);
}

#[test]
fn a_backslash_before_a_line_break_produces_no_character() {
    let (text, value) = docstring_text_and_chars("def f():\n    \"\"\"join it.\\\n  This\"\"\"\n");
    assert_eq!(text, "join it.  This");
    let dot_index = value.iter().position(|item| item.ch == '.').unwrap_or(0);
    assert_eq!(value[dot_index].line, LineNumber::new(2));
    assert_eq!(value[dot_index + 1].line, LineNumber::new(3));
}

#[test]
fn the_parts_of_a_literal_retain_their_line_numbers() {
    let (text, value) = docstring_text_and_chars("(\"A \"  # a note\n \"B\")\n");
    assert_eq!(text, "A B");
    let line_numbers: Vec<LineNumber> = value.iter().map(|item| item.line).collect();
    assert_eq!(line_numbers, [LineNumber::new(1), LineNumber::new(1), LineNumber::new(2)]);
}

#[test]
fn an_escape_that_python_rejects_stays_as_written() {
    for (source, expected) in [
        ("\"\"\"a\\x4 b\"\"\"\n", "a\\x4 b"),
        ("\"\"\"a\\u12 b\"\"\"\n", "a\\u12 b"),
        ("\"\"\"a\\Uffffffff b\"\"\"\n", "a\\Uffffffff b"),
        ("\"\"\"a\\N{NO SUCH NAME} b\"\"\"\n", "a\\N{NO SUCH NAME} b"),
        ("\"\"\"a\\N{} b\"\"\"\n", "a\\N{} b"),
        ("\"\"\"a\\N b\"\"\"\n", "a\\N b"),
        // A named sequence is not a name that `\N{name}` accepts.
        (
            "\"\"\"\\N{LATIN SMALL LETTER A WITH MACRON AND GRAVE}\"\"\"\n",
            "\\N{LATIN SMALL LETTER A WITH MACRON AND GRAVE}",
        ),
    ] {
        assert_eq!(docstring_text_and_chars(source).0, expected, "{source:?}");
    }
}

#[test]
fn a_lone_surrogate_becomes_the_replacement_character() {
    assert_eq!(docstring_text_and_chars("\"\"\"\\ud83d\"\"\"\n").0, "\u{fffd}");
    // Python separates the two surrogates of a pair, and so does the value.
    assert_eq!(docstring_text_and_chars("\"\"\"\\ud83d\\ude00\"\"\"\n").0, "\u{fffd}\u{fffd}");
}
