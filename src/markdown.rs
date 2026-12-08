// SPDX-License-Identifier: MIT
//! This module gives the findings for Markdown files under the prose rules of `tersely`.

use std::borrow::{Borrow, Cow};
use std::collections::{BTreeMap, HashSet};
use std::sync::{Arc, LazyLock};

use regex::Regex;

use crate::comments::extract::Comment;
use crate::diagnostic::{Finding, Severity};
use crate::document::{Piece, RawLine, Segment, Unit, View, markdown_segment};
use crate::ignores::{IgnorePattern, blank, mask};
use crate::text::{CONTINUATION_LEAD_RE, LINE_LEAD_RE, TagKind, Tags, label_of};

static DIRECTIVE_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::compile_regex(r"\A\s*(?:<!--\s*(tersely:.*?)\s*-->|\.\.\s+(tersely:.*?))\s*\z"));

static VALE_COMMENT_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"(<!--\s*)(vale)\b"));

pub(crate) static HARD_BREAK_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"(?: {2,}|\\)\z"));

static TRAILING_DIRECTIVE_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::compile_regex(r"\s*<!--\s*tersely:.*?-->\s*\\?\s*\z"));

/// Reports whether `path` matches a reStructuredText extension.
pub(crate) fn is_rst(path: &str) -> bool {
    std::path::Path::new(path).extension().is_some_and(|extension| extension == "rst")
}

/// Reports whether `path` is a document that Tersely reads whole, in Markdown or in reStructuredText.
pub(crate) fn is_document(path: &str) -> bool {
    is_markdown(path) || is_rst(path)
}

/// Reports whether `path` matches a Markdown extension.
pub(crate) fn is_markdown(path: &str) -> bool {
    [".md", ".markdown"].iter().any(|extension| path.ends_with(extension))
}

/// Extracts `tersely:` directive comments from Markdown HTML blocks and inline HTML, and from the comments of
/// reStructuredText.
pub(crate) fn directive_comments(view: &View) -> BTreeMap<usize, Comment> {
    let mut found = BTreeMap::new();
    let re = &*DIRECTIVE_RE;
    for (&number, text) in &view.html {
        if let Some(caps) = re.captures(text.trim_end_matches('\n'))
            && let Some(directive) = caps.get(1).or_else(|| caps.get(2))
        {
            found.insert(number, Comment::directive(directive.as_str()));
        }
    }
    for (&number, pieces) in &view.inline_html {
        for text in pieces {
            if let Some(caps) = re.captures(text)
                && let Some(directive) = caps.get(1).or_else(|| caps.get(2))
            {
                found.insert(number, Comment::directive(directive.as_str()));
            }
        }
    }
    found
}

/// Returns line numbers carrying an inline `tersely:` directive after prose text.
pub(crate) fn inline_directive_lines(view: &View) -> HashSet<usize> {
    let re = &*DIRECTIVE_RE;
    view.inline_html
        .iter()
        .filter(|(_, pieces)| pieces.iter().any(|text| re.is_match(text)))
        .map(|(&number, _)| number)
        .collect()
}

/// Reports standalone Vale comments such as `<!-- vale off -->` as `Suppression` errors.
pub(crate) fn vale_comments(view: &View, lines: &[String]) -> Vec<Finding> {
    let message = "Tersely does not read a comment of Vale: write a tersely: directive with a reason";
    let re = &*VALE_COMMENT_RE;
    view.html
        .keys()
        .filter_map(|&number| {
            lines
                .get(number.saturating_sub(1))
                .filter(|line| re.is_match(line))
                .map(|_| Finding::new(number, "Suppression", message, Severity::Error, 1))
        })
        .collect()
}

/// Blanks the word `vale` of each `<!-- vale ... -->` marker and each match of `block-ignores`.
/// It masks `token-ignores` too, and it keeps the line numbers intact.
pub(crate) fn blanked<'a>(
    text: &'a str,
    block_patterns: &[IgnorePattern],
    token_patterns: &[IgnorePattern],
) -> Cow<'a, str> {
    let text = VALE_COMMENT_RE
        .replace_all(text, |caps: &regex::Captures<'_>| format!("{}{}", &caps[1], " ".repeat(caps[2].len())));

    let text = if block_patterns.is_empty() {
        text
    } else {
        let mut byte_spans = Vec::new();
        for re in block_patterns {
            re.find_ranges(&text, &mut byte_spans);
        }
        if byte_spans.is_empty() { text } else { Cow::Owned(blank(&text, &byte_spans)) }
    };

    if token_patterns.is_empty() {
        return text;
    }
    let mut out = String::with_capacity(text.len());
    for (index, line) in text.split('\n').enumerate() {
        if index > 0 {
            out.push('\n');
        }
        let mut byte_spans = Vec::new();
        for re in token_patterns {
            re.find_ranges(line, &mut byte_spans);
        }
        if byte_spans.is_empty() {
            out.push_str(line);
        } else {
            out.push_str(&mask(line, &byte_spans));
        }
    }
    Cow::Owned(out)
}

/// Converts Markdown lines into a single `Segment` with ignores blanked and project labels stripped.
pub(crate) fn segment_of_file<S: Borrow<str>>(
    lines: &[S],
    block_patterns: &[IgnorePattern],
    token_patterns: &[IgnorePattern],
    tags: &Tags,
) -> Segment {
    let joined = lines.join("\n");
    let mut segment =
        markdown_segment(blanked(&joined, block_patterns, token_patterns).split('\n').map(str::to_string));
    for piece in &mut segment.pieces {
        let Some((kind, rest)) = label_of(&piece.text, tags) else {
            continue;
        };
        if kind == TagKind::Line {
            *piece = Piece { line: piece.line, text: String::new(), columns: Vec::new() };
        } else {
            let indent = piece.text.len() - piece.text.trim_start().len();
            let start = piece.text.len() - rest.len();
            piece.text.replace_range(indent..start, "");
            piece.columns.drain(indent..start);
        }
    }
    segment
}

/// Populates `unit.raw` with lead-stripped line text and the byte offset where each text starts in its line.
pub(crate) fn lead_free<S: Borrow<str>>(units: &mut [Unit], lines: &[S]) {
    for unit in units {
        let first = unit.first_line();
        let mut unit_raw = BTreeMap::new();
        for number in unit.line_numbers() {
            let line = lines[number - 1].borrow();
            let re = if number == first { &LINE_LEAD_RE } else { &CONTINUATION_LEAD_RE };
            let end_byte = re.find(line).map_or(0, |m| m.end());
            unit_raw.insert(number, RawLine { text: line[end_byte..].to_string(), first_offset: end_byte });
        }
        unit.raw = Arc::new(unit_raw);
    }
}

/// Removes inline `tersely:` directives from line ends so line width ignores trailing directives.
/// The lines stay borrowed when no line has one.
pub(crate) fn strip_inline_directives<'a>(view: &View, lines: &'a [String]) -> Cow<'a, [String]> {
    let kept = inline_directive_lines(view);
    if kept.is_empty() {
        return Cow::Borrowed(lines);
    }
    let trailing_re = &*TRAILING_DIRECTIVE_RE;
    Cow::Owned(
        lines
            .iter()
            .enumerate()
            .map(
                |(idx, line)| {
                    if kept.contains(&(idx + 1)) { trailing_re.replace(line, "").into_owned() } else { line.clone() }
                },
            )
            .collect(),
    )
}

/// Returns 1-based line numbers ending with a Markdown hard line break.
pub(crate) fn hard_break_lines(lines: &[String]) -> HashSet<usize> {
    let hard_re = &*HARD_BREAK_RE;
    lines.iter().enumerate().filter_map(|(idx, line)| hard_re.is_match(line).then_some(idx + 1)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::{Place, Scope, Span, narrow};
    use crate::ignores::compile_ignore_patterns;
    use std::error::Error;

    #[test]
    fn segment_of_file_handles_unicode_token_ignores_and_labels() {
        let tags = Tags::new(["Guide:"], ["cause:"]);
        let token_ignores = compile_ignore_patterns(&[r"\bMathOpt\b".to_string()]);
        let lines =
            vec!["\u{00a0}cause: café.".to_string(), "Guide: docs/a.md".to_string(), "Café MathOpt text.".to_string()];
        let seg = segment_of_file(&lines, &[], &token_ignores, &tags);
        assert_eq!(seg.pieces[0].text, "\u{00a0}café.");
        assert_eq!(seg.pieces[0].columns, [0, 0, 9, 10, 11, 12, 12, 14].map(Some));
        assert_eq!(seg.pieces[1].text, "");
        assert_eq!(seg.pieces[1].columns, Vec::new());
        assert_eq!(seg.pieces[2].text, "Café `_____` text.");
        assert_eq!(seg.pieces[2].columns.len(), seg.pieces[2].text.len());
    }

    #[test]
    fn an_ignored_non_ascii_text_keeps_the_byte_offsets_of_its_line() {
        let lines = vec!["\u{65e5}\u{672c} x \u{e9}.".to_string()];
        let seg =
            segment_of_file(&lines, &[], &compile_ignore_patterns(&["\u{65e5}\u{672c}".to_string()]), &Tags::default());
        assert_eq!(seg.pieces[0].text, "       x \u{e9}.");
        let x = lines[0].find('x').unwrap_or_default();
        assert_eq!(seg.pieces[0].columns[x], Some(narrow(x)));
        assert_eq!(seg.pieces[0].columns.len(), seg.pieces[0].text.len());
    }

    #[test]
    fn blanked_replaces_vale_comments_and_ignores() {
        let block_ignores = compile_ignore_patterns(&[r"Skip block\.".to_string()]);
        let text = "<!-- vale off -->\nSkip block.\nKeep.";
        let out = blanked(text, &block_ignores, &[]);
        assert_eq!(out, "<!--      off -->\n           \nKeep.");
    }

    #[test]
    fn lead_free_records_unicode_char_column() -> Result<(), Box<dyn Error>> {
        let mut unit = Unit::new(
            Scope::Paragraph,
            "Alpha.".to_string(),
            (0..6).map(|c| Some(Place::on(1, c + 4))).collect(),
            vec![Span::new(0, 6)],
        );
        let lines = vec!["> - Alpha.".to_string()];
        let mut units = vec![unit];
        lead_free(&mut units, &lines);
        assert_eq!(units[0].raw.get(&1), Some(&RawLine { text: "Alpha.".to_string(), first_offset: 4 }));
        unit = units.pop().ok_or("missing unit")?;
        assert_eq!(unit.line_numbers().collect::<Vec<_>>(), vec![1]);
        Ok(())
    }

    #[test]
    fn a_directive_comment_of_reststructuredtext_is_a_directive() {
        let mut view = View::default();
        view.html.insert(3, ".. tersely: off[Modals] quotes a guide".to_string());
        view.html.insert(5, ".. other: off".to_string());
        let found = directive_comments(&view);
        assert_eq!(found.keys().copied().collect::<Vec<_>>(), [3]);
    }
}
