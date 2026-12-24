// SPDX-License-Identifier: MIT
//! This module removes the comment syntax from each line of a comment.
//!
//! The comment syntax is what the language or its doc tool defines:
//!
//! - the marker of a line comment, such as `//`, or the marker of a line doc comment, such as `///`
//! - the opener and the closer of a block comment or a docstring
//!
//! If a docstring is not raw, the module also removes the `\` that continues the string at the end of a line.
//! The module also removes the blanks and star at the margin of a later line of a block comment of C, as in ` * text`.
//! The doc tools of C, such as Javadoc and Doxygen, remove that margin.
//! The module removes that margin from a plain block comment too.
//! So a line of ` *` alone contains no text in any block comment of C.
//!
//! Everything else on the line is its uncommented text, including a run of more marker characters or a banner.
//! The readers and the judgments decide whether that text is a banner, a tag or prose.

use std::borrow::Cow;
use std::ops::Range;

use super::{CommentForm, CommentLineOffset, comment_line_range};

pub(super) fn uncommented_ranges(
    form: CommentForm,
    opener: &str,
    line_strip_len: usize,
    lines: &[&str],
) -> Vec<Range<CommentLineOffset>> {
    if form.is_line() {
        return lines
            .iter()
            .map(|line_text| comment_line_range(line_strip_len.min(line_text.len())..line_text.len()))
            .collect();
    }
    let closer = closer_of(form);
    let is_c_block_comment = form.is_c_block();
    let backslash_continues_string = form.is_docstring() && !form.is_raw_docstring();
    let last_line_index = lines.len().saturating_sub(1);
    lines
        .iter()
        .enumerate()
        .map(|(line_index, line_text)| {
            let mut uncommented_start = if line_index == 0 { opener.len().min(line_text.len()) } else { 0 };
            let mut uncommented_end = if line_index == last_line_index {
                line_text.strip_suffix(closer.as_ref()).map_or(line_text.len(), str::len)
            } else {
                line_text.len()
            }
            .max(uncommented_start);
            // A `\` at the end of a line of a docstring continues the string, so the value has no line break there.
            // It is syntax of the string, as its quotation marks are.
            // A raw string retains the `\` and the line break in its value, so they stay.
            let trailing_backslash_count =
                line_text[uncommented_start..uncommented_end].bytes().rev().take_while(|&byte| byte == b'\\').count();
            if backslash_continues_string && line_index < last_line_index && trailing_backslash_count % 2 == 1 {
                uncommented_end -= 1;
            }
            if is_c_block_comment && line_index > 0 {
                let line_without_closer = &line_text[..uncommented_end];
                let indent_len = line_without_closer.len() - line_without_closer.trim_start().len();
                if line_without_closer[indent_len..].starts_with('*') {
                    uncommented_start = indent_len + 1;
                }
            }
            comment_line_range(uncommented_start..uncommented_end.max(uncommented_start))
        })
        .collect()
}

fn closer_of(form: CommentForm) -> Cow<'static, str> {
    match form {
        CommentForm::Line(_) => Cow::Borrowed(""),
        CommentForm::Block(block_kind) => block_kind.closer(),
        // A docstring closes with the quotation marks of its opener, without the prefix letters such as `r`.
        // The language reference of Python says so in "String and Bytes literals".
        CommentForm::Docstring(docstring) => Cow::Borrowed(docstring.quote.as_str()),
    }
}

#[cfg(test)]
mod tests {
    use crate::parse::comments_of;

    /// Returns the uncommented text of each line of the comments of `text` in the file `path`.
    fn uncommented(path: &str, text: &str) -> Vec<String> {
        comments_of(path, text)
            .unwrap_or_default()
            .iter()
            .flat_map(|comment| comment.lines.iter().map(|line| line.uncommented_text().to_string()))
            .collect()
    }

    #[test]
    fn a_line_comment_loses_only_the_marker_of_its_language() {
        assert_eq!(uncommented("a.py", "x = 1  # Counts.\n#   Indented\n"), [" Counts.", "   Indented"]);
        // A banner is the comment marker followed by text, so the rest of the run of `#` stays.
        assert_eq!(uncommented("a.py", "##########\n#### Title\n"), ["#########", "### Title"]);
        assert_eq!(uncommented("a.go", "//go:linkname x\nfunc f() {}\n"), ["go:linkname x"]);
        assert_eq!(uncommented("a.lua", "-- Plain.\nlocal x = 1\n"), [" Plain."]);
    }

    #[test]
    fn a_doc_comment_loses_the_marker_of_its_doc_tool() {
        assert_eq!(uncommented("a.rs", "/// Doc.\n//! Inner.\nfn f() {}\n"), [" Doc.", " Inner."]);
        // `////` opens a plain comment in Rust, so only `//` is syntax.
        assert_eq!(uncommented("a.rs", "//// Plain.\nfn f() {}\n"), ["// Plain."]);
        // Doxygen reads a run of `///` and `//!` lines as one doc comment, and each line loses its own marker.
        assert_eq!(uncommented("a.cpp", "/// First.\n//! Second.\nint x;\n"), [" First.", " Second."]);
        assert_eq!(uncommented("a.lua", "--- Doc.\nlocal function f() end\n"), [" Doc."]);
        // Javadoc and dartdoc strip only three slashes from `////`, so the fourth slash remains text.
        assert_eq!(uncommented("A.java", "//// Doc.\n////\nclass A {}\n"), ["/ Doc.", "/"]);
        assert_eq!(uncommented("a.dart", "//// Doc.\n////\nclass A {}\n"), ["/ Doc.", "/"]);
        // Go and YARD use the plain line comment marker of their language.
        // So `uncommented_text` strips no extra characters from `///` or `#:`.
        assert_eq!(uncommented("a.go", "package p\n\n/// Note.\nfunc F() {}\n"), ["/ Note."]);
        assert_eq!(uncommented("a.rb", "#:nodoc:\ndef f; end\n"), [":nodoc:"]);
    }

    #[test]
    fn a_block_comment_loses_its_opener_its_closer_and_the_star_of_its_margin() {
        assert_eq!(uncommented("A.java", "/** Returns the size. */\nint size();\n"), [" Returns the size. "]);
        assert_eq!(
            uncommented("A.java", "/**\n * Returns the size.\n */\nint size();\n"),
            ["", " Returns the size.", " "]
        );
        // A star after the margin is text, as the stars of a banner are.
        assert_eq!(uncommented("a.c", "/*****\n ** Title\n *****/\n"), ["****", "* Title", "***"]);
        assert_eq!(uncommented("a.lua", "--[==[\n* item\n]==]\n"), ["", "* item", ""]);
    }

    #[test]
    fn a_docstring_loses_its_prefix_and_its_quotation_marks() {
        let text = "def f():\n    r\"\"\"Summary.\n\n    More.\n    \"\"\"\n";
        assert_eq!(uncommented("a.py", text), ["Summary.", "", "    More.", "    "]);
    }

    #[test]
    fn a_docstring_loses_the_backslash_that_continues_its_string_unless_it_is_raw() {
        let text = "def f():\n    \"One \\\\ two \\\n    three.\"\n";
        assert_eq!(uncommented("a.py", text), ["One \\\\ two ", "    three."]);
        // An escaped backslash ends the line, and the line break stays in the value.
        let text = "def f():\n    \"\"\"One \\\\\n    two.\"\"\"\n";
        assert_eq!(uncommented("a.py", text), ["One \\\\", "    two."]);
        let text = "def f():\n    r\"\"\"One \\\n    two.\"\"\"\n";
        assert_eq!(uncommented("a.py", text), ["One \\", "    two."]);
    }
}
