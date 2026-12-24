// SPDX-License-Identifier: MIT AND BSD-3-Clause AND Ruby
//! This module implements the `markdown-dialect` rule, which reports the markup of a dialect in the prose of Markdown.

use std::ops::Range;
use std::sync::LazyLock;

use regex::Regex;

use crate::outcome::diagnostic::{Explanation, Finding, RuleDoc, RuleScope};
use crate::parse::{Language, Syntax, Unit, UnitBytes};
use crate::rules::report::push_unit_finding;
use crate::rules::{CheckContext, Rule};
use crate::text::position::ByteOffset;

/// This rule reports the markup of a dialect that a parser of CommonMark or GFM left in the prose.
/// A reader whose format has that markup reads it, so the markup reaches the prose only where the format lacks it.
pub(crate) struct MarkdownDialect;

/// These are the characters of `\w` in a class of a pattern of Python: those for which `str.isalnum` is true, and `_`.
const W: &str = r"\p{L}\p{N}_";
/// This pattern ports `RE` of `AdmonitionProcessor` (Python-Markdown 3.11.4, `markdown/extensions/admonition.py`).
static ADMONITION: LazyLock<Regex> =
    LazyLock::new(|| crate::compile_regex(&format!(r#"^!!! ?([{W}\-]+(?: +[{W}\-]+)*)(?: +"(.*?)")? *$"#)));
/// This pattern ports `START` of `DetailsProcessor` (pymdown-extensions 13.1.2, `pymdownx/details.py`).
static DETAILS: LazyLock<Regex> = LazyLock::new(|| {
    crate::compile_regex(&format!(
        r#"^\?{{3}}(\+)? ?(?:([{W}\-]+(?: +[{W}\-]+)*?)?(?: +"(.*?)")|([{W}\-]+(?: +[{W}\-]+)*?)) *$"#
    ))
});
/// This pattern ports `START` of `TabbedProcessor` (pymdown-extensions 13.1.2, `pymdownx/tabbed.py`).
static TABBED: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r#"^={3}(\+|\+!|!\+|!)? +"(.*?)" *$"#));
/// This pattern ports `RE_START` of `pymdownx/blocks/__init__.py` (pymdown-extensions 13.1.2).
static BLOCK_START: LazyLock<Regex> =
    LazyLock::new(|| crate::compile_regex(&format!(r"^[ ]{{0,3}}(/{{3,}})[ ]*([{W}-]+)[ ]*(?:\|[ ]*(.*?)[ ]*)?$")));
/// These are the names of blocks that `blocks.admonition`, `blocks.details` and `blocks.tab` register by default.
const BLOCK_NAMES: &[&str] = &[
    "admonition",
    "note",
    "attention",
    "caution",
    "danger",
    "error",
    "tip",
    "hint",
    "warning",
    "important",
    "details",
    "tab",
];

/// Reports whether `line` opens a block of an extension of Python-Markdown.
/// Such a block is an admonition, details, a tab, or a block of `pymdownx.blocks` with a default name.
fn is_extension_header(line: &str) -> bool {
    ADMONITION.is_match(line)
        || DETAILS.is_match(line)
        || TABBED.is_match(line)
        || BLOCK_START
            .captures(line)
            .is_some_and(|start| start.get(2).is_some_and(|name| BLOCK_NAMES.contains(&name.as_str())))
}

/// This pattern ports `WORD_REGEXPS['+']` of `RDoc::Markup::InlineParser` (`RDoc` 8.1.0,
/// `lib/rdoc/markup/inline_parser.rb`), with the `+` that opens the word pair.
/// `rdoc_markup` checks the characters around it, as the parser does.
static RDOC_CODE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"\+#?[a-zA-Z0-9_./:\[\]-]+[^\s]?\+"));
/// This ports the heading `(=+)(\s*)` of `RDoc::Markup::Parser#tokenize` (`RDoc` 8.1.0, `lib/rdoc/markup/parser.rb`).
/// The rule asks for whitespace after the `=`, so that a result such as `=> 3` is not a heading.
static RDOC_HEADING: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"\A=+[ \t]+\S"));
/// This pattern ports the label `(.*?)::( +|\r?$)` of `RDoc::Markup::Parser#tokenize`, with a label of one word.
/// A label of more words also matches text such as `or ::`.
static RDOC_LABEL: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"\A[A-Za-z0-9_][A-Za-z0-9_-]*::(?: +|\z)"));

/// Returns the ranges of the markup of `RDoc` in the unit.
/// That markup is a word between plus signs, and the marker of a heading or of a label at the start of a line.
fn rdoc_markup(unit: &Unit) -> Vec<Range<usize>> {
    let text = unit.text.as_str();
    let mut ranges = Vec::new();
    let mut start = 0;
    for line in text.split('\n') {
        if RDOC_HEADING.is_match(line) {
            ranges.push(start..start + line.len() - line.trim_start_matches('=').len());
        } else if let Some(label) = RDOC_LABEL.find(line)
            && let Some(colons) = line[..label.end()].find("::")
        {
            ranges.push(start..start + colons + 2);
        }
        start += line.len() + 1;
    }
    // `InlineParser#scan_token` accepts no word pair after an alphanumeric character.
    // The look-ahead `(?=[^a-zA-Z0-9]|\z)` of `WORD_REGEXPS` ends the word pair.
    let is_alphanumeric = |ch: Option<char>| ch.is_some_and(|ch| ch.is_ascii_alphanumeric());
    for code in RDOC_CODE.find_iter(text) {
        if !is_alphanumeric(text[..code.start()].chars().next_back())
            && !is_alphanumeric(text[code.end()..].chars().next())
        {
            ranges.push(code.start()..code.end());
        }
    }
    ranges.sort_unstable_by_key(|range| (range.start, range.end));
    ranges
}

/// This pattern matches `-#` and `[TOC]` at the start of a line (Doxygen 1.18.0, `src/markdown.cpp`).
/// `-#` marks a numbered list item, and `[TOC]` marks a table of contents.
/// CommonMark reads both as text.
static DOXYGEN_MARKUP: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"\A[ \t]*(-#|\[TOC\])(?:[ \t]|\z)"));

/// Returns the ranges of the markup of Doxygen at the start of each line of the unit.
fn doxygen_markup(unit: &Unit) -> Vec<Range<usize>> {
    let mut ranges = Vec::new();
    let mut start = 0;
    for line in unit.text.split('\n') {
        if let Some(markup) = DOXYGEN_MARKUP.captures(line).and_then(|captures| captures.get(1)) {
            ranges.push(start + markup.start()..start + markup.end());
        }
        start += line.len() + 1;
    }
    ranges
}

impl MarkdownDialect {
    fn push_markup_finding(
        &self,
        ctx: &CheckContext<'_>,
        findings: &mut Vec<Finding>,
        unit: &Unit,
        range: Range<usize>,
    ) {
        let start = ByteOffset::new(range.start);
        let source_text = unit.source_text(range, ctx.measured_lines);
        let message = format!(
            "'{}' is markup of a dialect, not of CommonMark or GFM: write standard Markdown, or place it between `tersely-off[markdown-dialect]: <why it stays>` and `tersely-on`",
            source_text.trim()
        );
        push_unit_finding(self, ctx, findings, unit, start, message);
    }
}

/// This pattern matches a reStructuredText role, such as `:py:func:`.
/// A role consists of a `simplename` of docutils between two colons.
static ROLE_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r":[\w&&[^_]]+(?:[-._+:][\w&&[^_]]+)*:"));

#[derive(Clone, Copy)]
enum Side {
    Before,
    After,
}

/// Returns the source byte immediately before or after the colon at `at` in the unit.
/// The text of a code span contains no backtick, so the backtick of a role appears only in the source.
fn byte_next_to(ctx: &CheckContext<'_>, unit: &Unit, at: ByteOffset<UnitBytes>, side: Side) -> Option<u8> {
    let place = unit.places().get(at.get()).copied().flatten()?;
    let line = ctx.measured_lines.get(place.line.index())?;
    let neighbor = match side {
        Side::After => place.offset.get() + 1,
        Side::Before => place.offset.get().checked_sub(1)?,
    };
    line.as_bytes().get(neighbor).copied()
}

/// Reports whether the character of the unit before `at` is not a part of a word, or the unit starts there.
fn word_ends_before(text: &str, at: ByteOffset<UnitBytes>) -> bool {
    text[..at.get()].chars().next_back().is_none_or(|ch| !ch.is_alphanumeric() && ch != '_')
}

/// Reports whether the character of the unit at `at` is not a part of a word, or the unit ends there.
fn word_ends_at(text: &str, at: ByteOffset<UnitBytes>) -> bool {
    text[at.get()..].chars().next().is_none_or(|ch| !ch.is_alphanumeric() && ch != '_')
}

/// Returns the ranges of the roles of reStructuredText in the unit, each right before or right after a code span.
fn roles(ctx: &CheckContext<'_>, unit: &Unit) -> Vec<Range<usize>> {
    let text = unit.text.as_str();
    ROLE_RE
        .find_iter(text)
        .filter(|role| {
            let role_start = ByteOffset::new(role.start());
            let role_end = ByteOffset::new(role.end());
            let last_colon = ByteOffset::new(role.end() - 1);
            let is_before_code =
                word_ends_before(text, role_start) && byte_next_to(ctx, unit, last_colon, Side::After) == Some(b'`');
            let is_after_code =
                byte_next_to(ctx, unit, role_start, Side::Before) == Some(b'`') && word_ends_at(text, role_end);
            is_before_code || is_after_code
        })
        .map(|role| role.start()..role.end())
        .collect()
}

impl Rule for MarkdownDialect {
    fn id(&self) -> &'static str {
        "markdown-dialect"
    }

    fn description(&self) -> &'static str {
        "Markup of a dialect in the prose of Markdown, such as a role of reStructuredText or an admonition."
    }

    fn scope(&self) -> RuleScope {
        RuleScope::Prose
    }

    fn doc(&self) -> RuleDoc {
        RuleDoc {
            file_name: "a.py",
            bad_example: "# Call :func:`run` first.\nx = 1\n".to_string(),
            good_example: "# Call `run` first.\nx = 1\n".to_string(),
            explanation: Explanation {
                coverage: &[
                    "The rule reports markup in the prose of Markdown that neither CommonMark nor GFM reads, such as these:",
                    "",
                    "- A role of reStructuredText right before or after a code span, such as `:func:`",
                    "- A line that opens a block of an extension of Python-Markdown, such as the admonition `!!! note`, details or a tab",
                    "- In a Ruby file, the markup of RDoc: `+code+`, a title such as `== Usage`, or a label such as `NOTE::`",
                    "- In a C or C++ file, `-#` and `[TOC]` of Doxygen at the start of a line",
                    "",
                    "It reads the prose that Tersely reads as CommonMark or GFM.",
                    "That is a Markdown file, a plain comment, and a doc comment of a Markdown format, such as rustdoc or the styles of mkdocstrings.",
                    "The readers of reStructuredText read its roles.",
                    "So a reStructuredText file and a docstring of the style `google`, `numpy` or `sphinx` have no finding.",
                ],
                reason: &["Tersely reads such markup as text, so the rules read the marks as words of a sentence."],
                resolution: &[
                    "- Write the text in CommonMark or GFM.",
                    "- If a Python docstring contains roles of reStructuredText, name `google`, `numpy` or `sphinx` in `[doc-formats]`.",
                    "- Put markup that standard Markdown cannot write, such as a tab, between `tersely-off[markdown-dialect]: <why it stays>` and `tersely-on`.",
                ],
            },
        }
    }

    fn check(&self, ctx: &CheckContext<'_>, findings: &mut Vec<Finding>) {
        // The markup of `RDoc` is a dialect of Ruby.
        // Elsewhere its forms represent other text, such as `=> [1, 2]`.
        let language = ctx.comment_context().and_then(|comments| comments.language);
        let is_ruby = language == Some(Language::Ruby);
        // The Markdown of Doxygen is a dialect only in C and C++ files.
        // Elsewhere `-#` can be other text.
        let is_c_or_cpp = matches!(language, Some(Language::C | Language::Cpp));
        for unit in ctx.prose.units.iter().filter(|unit| unit.syntax == Syntax::CommonMark) {
            let mut start = 0;
            for line in unit.text.split('\n') {
                if is_extension_header(line) {
                    self.push_markup_finding(ctx, findings, unit, start..start + line.len());
                }
                start += line.len() + 1;
            }
            for range in roles(ctx, unit) {
                self.push_markup_finding(ctx, findings, unit, range);
            }
            if is_ruby {
                for range in rdoc_markup(unit) {
                    self.push_markup_finding(ctx, findings, unit, range);
                }
            }
            if is_c_or_cpp {
                for range in doxygen_markup(unit) {
                    self.push_markup_finding(ctx, findings, unit, range);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::is_extension_header;

    #[test]
    fn a_header_of_an_extension_matches_its_pattern_of_python_markdown_or_pymdown_extensions() {
        for line in [
            "!!! note",
            "!!!note",
            "!!! warning \"Read this\"",
            "??? tip",
            "???+ note \"Open\"",
            "=== \"Tab\"",
            "===+ \"Tab\"",
            "/// note | Title",
            "//// details",
        ] {
            assert!(is_extension_header(line), "{line}");
        }
        for line in ["!!! WARNING !!!", "=== Tab", "/// version-added", "///", "?? tip", "Call it !!! now."] {
            assert!(!is_extension_header(line), "{line}");
        }
    }
}
