// SPDX-License-Identifier: MIT
//! Reads a file of source code, or a Markdown or reStructuredText document.
//! The result holds the comments and the prose that a caller checks.

use std::borrow::Borrow;
use std::collections::{BTreeMap, BTreeSet, HashSet};

use super::comments::classify::{Classified, classify, mark_code, own_code_lines};
use super::comments::directives::directive_lines;
use super::comments::doc_formats::DocStyle;
use super::comments::doc_formats::go::{go_doc_names, mark_example_output};
use super::comments::extract::{Comment, Language, comments_of, language_of};
use super::comments::ignores::blank_ignored;
use super::document::{ProseMap, Segment};
use super::ignores::IgnorePattern;
use super::markdown::{is_markdown, is_rst, segment_of_file};
use super::prose::markdown::Markdown;
use super::prose::rst::Rst;
use super::prose::{Format, read_segments};
use super::text::Tags;

static MARKDOWN_FILE: Markdown = Markdown::file();

/// The options that change how extraction reads a file.
#[derive(Clone, Copy, Debug)]
pub struct ReadOptions<'a> {
    pub doc_style: DocStyle,
    pub block_patterns: &'a [IgnorePattern],
    pub token_patterns: &'a [IgnorePattern],
    pub tags: &'a Tags,
    /// A comment that starts with one of these names and a colon, such as `name: off`, is a directive of a tool.
    /// It holds no prose.
    pub directive_prefixes: &'a [&'a str],
}

/// This struct holds the extracted and classified comments of one source file.
pub struct CodeRead {
    pub comments: BTreeMap<usize, Comment>,
    pub lines: Vec<String>,
    pub directives: BTreeSet<usize>,
    pub classified: Classified,
    pub language: Option<Language>,
}

impl CodeRead {
    /// Returns the `(line, column)` places where a Go doc comment opens with the name of its item.
    #[must_use]
    pub fn go_doc_names(&self) -> HashSet<(usize, usize)> {
        go_doc_names(&self.lines, &self.comments)
    }
}

/// Reads the comments of the source file `text` of the kind `kind`, or returns `None` for a kind without comments.
pub fn read_code(kind: &str, text: &str, options: &ReadOptions<'_>) -> Option<CodeRead> {
    let mut comments = comments_of(kind, text)?;
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    if kind.ends_with("_test.go") {
        mark_example_output(text, &mut comments);
    }
    let language = language_of(kind);
    let style = options.doc_style;
    let own = own_code_lines(&lines, &comments, language, style);
    mark_code(&mut comments, &own);
    blank_ignored(&mut comments, &mut lines, options.block_patterns, options.token_patterns);
    let directives = directive_lines(&comments, options.directive_prefixes);
    let classified = classify(&lines, &comments, &directives, options.tags, language, style);
    Some(CodeRead { comments, lines, directives, classified, language })
}

/// This struct holds the lines of a Markdown or reStructuredText file, its segment and the format that reads it.
pub struct DocumentRead {
    pub lines: Vec<String>,
    /// The segment of the whole file, which `read_segments` reads, or `None` when the caller asked for none.
    pub segment: Option<Segment>,
    pub format: &'static dyn Format,
}

/// Reads the document `text` of the kind `kind`, or returns `None` when the kind is not a Markdown or a
/// reStructuredText file.
/// With `with_segment`, the result holds the segment of the file.
pub fn read_document(kind: &str, text: &str, options: &ReadOptions<'_>, with_segment: bool) -> Option<DocumentRead> {
    let format = document_format(kind)?;
    let lines: Vec<String> = text.lines().map(str::to_string).collect();
    let segment = with_segment.then(|| document_segment(&lines, options));
    Some(DocumentRead { lines, segment, format })
}

/// Returns the format of the document at `path`, which is a Markdown file or a reStructuredText file, or `None`.
fn document_format(path: &str) -> Option<&'static dyn Format> {
    if is_markdown(path) {
        Some(&MARKDOWN_FILE)
    } else if is_rst(path) {
        Some(&Rst)
    } else {
        None
    }
}

fn document_segment<S: Borrow<str>>(lines: &[S], options: &ReadOptions<'_>) -> Segment {
    segment_of_file(lines, options.block_patterns, options.token_patterns, options.tags)
}

/// Reads the `lines` of a Markdown file into its `ProseMap`.
pub fn read_markdown<S: Borrow<str>>(lines: &[S], options: &ReadOptions<'_>) -> ProseMap {
    read_segments(&MARKDOWN_FILE, &[document_segment(lines, options)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_format_of_a_path_follows_its_extension() {
        let options = ReadOptions {
            doc_style: DocStyle::default(),
            block_patterns: &[],
            token_patterns: &[],
            tags: &Tags::default(),
            directive_prefixes: &[],
        };
        for (kind, found) in [("a.md", true), ("a.markdown", true), ("a.rst", true), ("a.rs", false)] {
            assert_eq!(read_document(kind, "A line.\n", &options, false).is_some(), found, "{kind}");
        }
    }
}
