// SPDX-License-Identifier: MIT
//! This module classifies comment lines into prose segments and non-prose reasons.

use std::collections::{BTreeMap, HashSet};
use std::sync::LazyLock;

use regex::Regex;

use crate::comments::doc_formats::commonmark::indent_of;
use crate::comments::doc_formats::{DocFormat, DocStyle, Role, Row, block_joins, reader_for};
use crate::comments::extract::{Comment, DOCSTRING, Language, is_banner};
use crate::comments::ignores::align;
use crate::document::{Piece, Segment, places_of};
use crate::text::{
    BLOCK_MARKERS, TagKind, Tags, blank_spans, directive_find_first, directive_find_ranges, directive_match_start,
    directive_strip_all, is_code_like, is_license, is_list_item, is_tool_marker, tag_of,
};

/// Why the classifier skips a comment line from prose checks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NotProseReason {
    Code,
    License,
    Directive,
    Tool,
    Banner,
    CommentedCode,
    LineTag,
    Markup,
    Aligned,
}

/// Prose segments extracted from comments along with reasons for skipped lines.
#[derive(Clone, Debug, Default)]
pub(crate) struct Classified {
    pub(crate) segments: Vec<Segment>,
    pub(crate) not_prose: BTreeMap<usize, NotProseReason>,
}

static CLOSING_CODE_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::compile_regex(r"\A\s*(?:\}[\s;,)]*|#\s*(?:endif|else)\b.*)\z"));

static PINNED_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"\b[0-9a-f]{40}\s*\z"));

static VERSION_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"\Av?\d+(?:\.\d+)*\S*\z"));

/// The source lines of a file, with the first line at or after each line that holds `*/`.
struct SourceLines<'a> {
    text: &'a [String],
    /// `close_from[i]` is the index of the first line from the index `i` on that holds `*/`, or the line count.
    close_from: Vec<usize>,
}

impl<'a> SourceLines<'a> {
    fn new(text: &'a [String]) -> Self {
        let mut close_from = vec![text.len(); text.len() + 1];
        for (at, line) in text.iter().enumerate().rev() {
            close_from[at] = if line.contains("*/") { at } else { close_from[at + 1] };
        }
        Self { text, close_from }
    }
}

impl std::ops::Deref for SourceLines<'_> {
    type Target = [String];

    fn deref(&self) -> &[String] {
        self.text
    }
}

/// Reports whether the block comment that is open on line `number` from `column` closes with code after it.
fn code_after_close(lines: &SourceLines<'_>, number: usize, column: usize) -> bool {
    let Some(first) = lines.get(number.saturating_sub(1)) else {
        return false;
    };
    let rest = &first[column..];
    let closing =
        if rest.contains("*/") { rest } else { lines.get(lines.close_from[number]).map_or("", String::as_str) };
    closing.split_once("*/").is_some_and(|(_, after)| !after.trim().is_empty())
}

/// The fields of a comment line that decide why it is not prose, borrowed so that a changed text costs no clone.
struct Reading<'a> {
    text: &'a str,
    marker: &'a str,
    code: bool,
    after_code: bool,
    column: usize,
}

impl<'a> From<&'a Comment> for Reading<'a> {
    fn from(comment: &'a Comment) -> Self {
        Self {
            text: &comment.text,
            marker: &comment.marker,
            code: comment.code,
            after_code: comment.after_code,
            column: comment.column,
        }
    }
}

fn tool_label(lines: &SourceLines<'_>, number: usize, comment: &Reading<'_>) -> bool {
    let Some(line) = lines.get(number.saturating_sub(1)) else {
        return false;
    };
    let code = &line[..comment.column];
    if is_tool_marker(comment.text) || CLOSING_CODE_RE.is_match(code) {
        return true;
    }
    if PINNED_RE.is_match(code.trim_end()) && VERSION_RE.is_match(comment.text.trim()) {
        return true;
    }
    comment.marker.starts_with("/*") && code_after_close(lines, number, comment.column)
}

/// A tag or a linter directive that starts a row, with the text after it.
struct TagSplit<'a> {
    kind: TagKind,
    /// The text after the tag, which is a suffix of the row.
    rest: &'a str,
}

impl TagSplit<'_> {
    /// Returns the byte offset of `self.rest` in `text`.
    fn rest_byte(&self, text: &str) -> usize {
        text.len() - self.rest.len()
    }
}

/// Returns the tag that starts `text`, or a linter directive that starts it when `allow_directive` holds.
/// A directive counts as the tag of a paragraph, and the text after it loses the characters that join it to its reason.
fn split_tag<'a>(text: &'a str, tags: &Tags, allow_directive: bool) -> Option<TagSplit<'a>> {
    if let Some((kind, rest)) = tag_of(text, tags) {
        return Some(TagSplit { kind, rest });
    }
    if !allow_directive {
        return None;
    }
    let start = text.trim_start();
    let (_, end) = directive_find_first(start).filter(|&(first, _)| first == 0)?;
    Some(TagSplit { kind: TagKind::Paragraph, rest: start[end..].trim_start_matches([' ', '#', ':', '-']) })
}

/// Returns line numbers of doc comments whose format reader classifies code itself.
pub(crate) fn own_code_lines(
    lines: &[String],
    comments: &BTreeMap<usize, Comment>,
    language: Option<Language>,
    style: DocStyle,
) -> HashSet<usize> {
    let mut found = HashSet::new();
    for block in blocks(lines, comments, None, None) {
        if let Some(&first_line) = block.first()
            && let Some(first) = comments.get(&first_line)
            && let Some(reader) = reader_for(language, &first.marker, style, lines, &block)
            && reader.own_code()
        {
            found.extend(block);
        }
    }
    found
}

/// Marks fenced code blocks and prompt lines as code outside docstrings and `own`.
pub(crate) fn mark_code(comments: &mut BTreeMap<usize, Comment>, own: &HashSet<usize>) {
    let mut fenced = false;
    let mut previous: Option<usize> = None;
    let mut previous_marker = String::new();
    for (&number, comment) in comments.iter_mut() {
        if comment.marker == DOCSTRING || own.contains(&number) {
            previous = None;
            continue;
        }
        if previous.is_none_or(|prev| prev + 1 != number) || comment.marker != previous_marker || comment.after_code {
            fenced = false;
        }
        previous = Some(number);
        previous_marker.clone_from(&comment.marker);
        let trimmed = comment.text.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            fenced = !fenced;
            comment.code = true;
            continue;
        }
        let prompt = trimmed.starts_with(">>>") || trimmed.starts_with("$ ");
        comment.code = comment.code || fenced || prompt;
    }
}

fn dedent_pieces(pieces: Vec<Piece>, skip: usize) -> Vec<Piece> {
    let mut result = Vec::with_capacity(pieces.len());
    let mut run: Vec<(usize, Piece)> = Vec::new();

    let flush = |run: &mut Vec<(usize, Piece)>, result: &mut Vec<Piece>| {
        let base = run
            .iter()
            .filter(|(idx, _)| *idx >= skip)
            .map(|(_, piece)| piece.text.len() - piece.text.trim_start().len())
            .min()
            .unwrap_or(0);
        for (idx, piece) in run.drain(..) {
            if idx < skip {
                result.push(piece);
            } else {
                let cut = piece.text.floor_char_boundary(base);
                result.push(Piece {
                    line: piece.line,
                    text: piece.text[cut..].to_string(),
                    columns: piece.columns[cut..].to_vec(),
                });
            }
        }
    };

    for (idx, piece) in pieces.into_iter().enumerate() {
        if piece.text.trim().is_empty() {
            flush(&mut run, &mut result);
            result.push(piece);
        } else {
            run.push((idx, piece));
        }
    }
    flush(&mut run, &mut result);
    result
}

fn still_open(lines: &[String], number: usize, comment: &Comment) -> bool {
    if !comment.marker.starts_with("/*") {
        return false;
    }
    let Some(line) = number.checked_sub(1).and_then(|i| lines.get(i)) else {
        return false;
    };
    !line.get(comment.column + 2..).unwrap_or_default().contains("*/")
}

/// Groups consecutive comment lines into blocks according to markers and joining rules.
pub(crate) fn blocks(
    lines: &[String],
    comments: &BTreeMap<usize, Comment>,
    language: Option<Language>,
    style: Option<DocStyle>,
) -> Vec<Vec<usize>> {
    let mut found: Vec<Vec<usize>> = Vec::new();
    for (&number, comment) in comments {
        let joins = if let Some(last_block) = found.last()
            && let Some(&last) = last_block.last()
            && last + 1 == number
            && let Some(previous) = comments.get(&last)
        {
            let first_marker = &comments[&last_block[0]].marker;
            !comment.after_code
                && (previous.marker == comment.marker
                    || style.is_some_and(|st| block_joins(language, first_marker, &comment.marker, st)))
                && (!previous.after_code || still_open(lines, last, previous))
        } else {
            false
        };
        if joins {
            if let Some(last_block) = found.last_mut() {
                last_block.push(number);
            }
        } else {
            found.push(vec![number]);
        }
    }
    found
}

fn text_of(lines: &[String], number: usize, comment: &Comment) -> (String, Vec<Option<usize>>) {
    let line = lines.get(number - 1).map_or("", String::as_str);
    if !BLOCK_MARKERS.contains(&comment.marker.as_str()) && !comment.after_code {
        let stripped = line.trim_start();
        if stripped.starts_with(&comment.marker) {
            let lead_bytes = line.len() - stripped.len();
            let mut start_byte = lead_bytes + comment.marker.len();
            if line[start_byte..].starts_with(' ') {
                start_byte += 1;
            }
            return (line[start_byte..].to_string(), places_of(&line[start_byte..], start_byte));
        }
    }
    let begin = if comment.after_code { comment.column } else { 0 };
    let columns = align(&comment.text, line, begin);
    if comment.after_code {
        let trimmed = comment.text.trim_start();
        let lead_bytes = comment.text.len() - trimmed.len();
        return (trimmed.to_string(), columns[lead_bytes..].to_vec());
    }
    (comment.text.clone(), columns)
}

fn reason_of(
    lines: &SourceLines<'_>,
    number: usize,
    comment: &Reading<'_>,
    directives: &HashSet<usize>,
) -> Option<NotProseReason> {
    let text = comment.text;
    if comment.code {
        return Some(NotProseReason::Code);
    }
    if is_license(text) {
        return Some(NotProseReason::License);
    }
    if directives.contains(&number) || (directive_match_start(text) && directive_strip_all(text).trim().is_empty()) {
        return Some(NotProseReason::Directive);
    }
    if is_tool_marker(text) || (comment.after_code && tool_label(lines, number, comment)) {
        return Some(NotProseReason::Tool);
    }
    if comment.marker.starts_with("/*") && !comment.after_code && code_after_close(lines, number, 0) {
        return Some(NotProseReason::Tool);
    }
    if is_banner(text) {
        return Some(NotProseReason::Banner);
    }
    if is_code_like(text) {
        return Some(NotProseReason::CommentedCode);
    }
    None
}

/// Replaces each character of a directive in `text` with a space that keeps the place of that character.
fn blank_directives(text: &str, columns: &[Option<usize>]) -> (String, Vec<Option<usize>>) {
    let ranges = directive_find_ranges(&blank_spans(text));
    if ranges.is_empty() {
        return (text.to_string(), columns.to_vec());
    }
    let mut out = String::with_capacity(text.len());
    let mut kept = Vec::with_capacity(columns.len());
    for (at, ch) in text.char_indices() {
        if ranges.iter().any(|&(start, end)| start <= at && at < end) {
            out.push(' ');
            kept.push(columns[at]);
        } else {
            out.push(ch);
            kept.extend_from_slice(&columns[at..at + ch.len_utf8()]);
        }
    }
    (out, kept)
}

fn close_rows(
    segment: &mut Option<Segment>,
    blanks: &mut Vec<Piece>,
    dedent: bool,
    cut: bool,
    result: &mut Classified,
) {
    if let Some(mut seg) = segment.take()
        && seg.pieces.iter().any(|p| !p.text.trim().is_empty())
    {
        if dedent {
            seg.pieces = dedent_pieces(seg.pieces, usize::from(cut));
        }
        result.segments.push(seg);
    }
    blanks.clear();
}

struct RowContext<'a> {
    lines: &'a SourceLines<'a>,
    comments: &'a BTreeMap<usize, Comment>,
    directives: &'a HashSet<usize>,
    tags: &'a Tags,
    format: &'static dyn DocFormat,
    style: DocStyle,
}

struct RowAnalysis {
    text: String,
    columns: Vec<Option<usize>>,
    reason: Option<NotProseReason>,
    kind: Option<TagKind>,
    /// The byte offset in `text` where the text after a paragraph tag starts.
    rest_byte: usize,
}

fn build_rows(ctx: &RowContext<'_>, block: &[usize]) -> Vec<Row> {
    let mut rows: Vec<Row> = block
        .iter()
        .map(|&number| {
            let comment = &ctx.comments[&number];
            let (text, columns) = text_of(ctx.lines, number, comment);
            Row {
                number,
                text,
                columns,
                marker: comment.marker.clone(),
                role: None,
                start: 0,
                begin: false,
                tagged: false,
                explicit: false,
            }
        })
        .collect();
    for row in &mut rows {
        if ctx.comments[&row.number].code && !ctx.format.own_code() {
            row.role = Some(Role::Code);
        }
    }
    ctx.format.read(&mut rows, ctx.tags, ctx.style);
    rows
}

fn analyze_row(ctx: &RowContext<'_>, row: &Row, in_item: bool, in_tag: bool) -> RowAnalysis {
    let comment = &ctx.comments[&row.number];
    let start_byte = row.start.min(row.text.len());
    let mut text = row.text[start_byte..].to_string();
    let mut columns = row.columns[start_byte..].to_vec();
    if !matches!(row.role, Some(Role::Markup | Role::Code)) {
        ctx.format.clean(&mut text, &mut columns);
    }

    let mut reason;
    let mut kind: Option<TagKind> = None;
    let mut rest_byte = 0usize;

    if row.role == Some(Role::Markup) {
        reason = Some(NotProseReason::Markup);
    } else if row.role == Some(Role::Code) {
        reason = Some(NotProseReason::Code);
    } else {
        let adjusted = Reading {
            text: &text,
            marker: &comment.marker,
            code: comment.code && !ctx.format.own_code(),
            after_code: comment.after_code,
            column: comment.column,
        };
        reason = reason_of(ctx.lines, row.number, &adjusted, ctx.directives);
        let row_indent = indent_of(&row.text);
        if reason.is_none() && row.role.is_none() && row_indent > 0 && !comment.after_code {
            let continues = (in_item && row_indent >= 2) || in_tag;
            if !continues {
                reason = Some(NotProseReason::Aligned);
            }
        }
        if reason.is_none()
            && let Some(split) = split_tag(&text, ctx.tags, row.role.is_none())
        {
            kind = Some(split.kind);
            rest_byte = split.rest_byte(&text);
            if split.kind == TagKind::Line {
                reason = Some(NotProseReason::LineTag);
            }
        }
    }

    RowAnalysis { text, columns, reason, kind, rest_byte }
}

fn classify_rows(ctx: &RowContext<'_>, block: &[usize], result: &mut Classified) {
    let rows = build_rows(ctx, block);
    let mut segment: Option<Segment> = None;
    let mut blanks: Vec<Piece> = Vec::new();
    let mut cut = false;
    let mut in_item = false;
    let mut in_tag = false;

    for row in &rows {
        if row.blank() {
            in_item = false;
            in_tag = false;
            if segment.is_some() {
                blanks.push(Piece { line: row.number, text: String::new(), columns: Vec::new() });
            }
            continue;
        }
        let analysis = analyze_row(ctx, row, in_item, in_tag);
        if let Some(found_reason) = analysis.reason {
            result.not_prose.insert(row.number, found_reason);
            in_item = false;
            in_tag = row.role == Some(Role::Markup) && row.tagged;
            close_rows(&mut segment, &mut blanks, ctx.format.dedent(), cut, result);
            continue;
        }

        let mut text = analysis.text;
        let mut columns = analysis.columns;
        let mut begin = row.begin;
        let mut tagged = row.tagged;
        let mut inside = row.start > 0;
        if analysis.kind == Some(TagKind::Paragraph) || tagged {
            in_item = is_list_item(&text);
            in_tag = true;
        } else if !text.trim().is_empty() && indent_of(&text) == 0 {
            let item = is_list_item(&text);
            in_item = item || in_item;
            in_tag = in_tag && !item;
        }

        if analysis.kind == Some(TagKind::Paragraph) {
            text = text[analysis.rest_byte..].to_string();
            columns = columns[analysis.rest_byte..].to_vec();
            begin = true;
            tagged = true;
            inside = true;
        }
        if begin {
            close_rows(&mut segment, &mut blanks, ctx.format.dedent(), cut, result);
        }
        if segment.is_none() {
            cut = inside;
            segment = Some(Segment {
                pieces: Vec::new(),
                tagged,
                tag_line: if tagged && text.trim().is_empty() { Some(row.number) } else { None },
            });
        } else if let Some(seg) = segment.as_mut() {
            seg.pieces.append(&mut blanks);
        }
        blanks.clear();
        if let Some(seg) = segment.as_mut() {
            let (text, columns) = blank_directives(&text, &columns);
            seg.pieces.push(Piece { line: row.number, text, columns });
        }
    }
    close_rows(&mut segment, &mut blanks, ctx.format.dedent(), cut, result);
}

fn close_plain(segment: &mut Option<Segment>, result: &mut Classified) {
    if let Some(seg) = segment.take()
        && seg.pieces.iter().any(|p| !p.text.trim().is_empty())
    {
        result.segments.push(seg);
    }
}

/// Classifies the comments of a file into prose `Segment` values and `not_prose` line reasons.
pub(crate) fn classify(
    lines: &[String],
    comments: &BTreeMap<usize, Comment>,
    directives: &HashSet<usize>,
    tags: &Tags,
    language: Option<Language>,
    style: DocStyle,
) -> Classified {
    let mut result = Classified::default();
    let lines = &SourceLines::new(lines);
    for block in blocks(lines, comments, language, Some(style)) {
        let first_marker = &comments[&block[0]].marker;
        if let Some(format) = reader_for(language, first_marker, style, lines, &block) {
            let ctx = RowContext { lines, comments, directives, tags, format, style };
            classify_rows(&ctx, &block, &mut result);
            continue;
        }
        let mut segment: Option<Segment> = None;
        let mut in_item = false;
        let mut in_tag = false;

        for number in block {
            let comment = &comments[&number];
            let (mut text, mut columns) = text_of(lines, number, comment);
            let mut reason = reason_of(lines, number, &Reading::from(comment), directives);
            let indent = indent_of(&text);
            if reason.is_none() && indent > 0 && !comment.after_code {
                let continues = (in_item && indent >= 2) || in_tag;
                if !continues {
                    reason = Some(NotProseReason::Aligned);
                }
            }
            if reason.is_some() || text.trim().is_empty() {
                in_item = false;
                in_tag = false;
            }
            if let Some(found_reason) = reason {
                result.not_prose.insert(number, found_reason);
                close_plain(&mut segment, &mut result);
                continue;
            }
            let split = split_tag(&text, tags, true);
            let kind = split.as_ref().map(|found| found.kind);
            if kind == Some(TagKind::Line) {
                result.not_prose.insert(number, NotProseReason::LineTag);
                in_item = false;
                in_tag = false;
                close_plain(&mut segment, &mut result);
                continue;
            }
            if !text.trim().is_empty() && indent_of(&text) == 0 {
                let item = is_list_item(&text);
                in_item = item || (in_item && kind.is_none());
                in_tag = kind == Some(TagKind::Paragraph) || (in_tag && !item);
            }
            if let Some(split) = split.filter(|found| found.kind == TagKind::Paragraph) {
                close_plain(&mut segment, &mut result);
                let rest_byte = split.rest_byte(&text);
                let new_text = split.rest.to_string();
                text = new_text;
                columns = columns[rest_byte..].to_vec();
            }
            let seg = segment.get_or_insert_with(|| Segment {
                pieces: Vec::new(),
                tagged: kind == Some(TagKind::Paragraph),
                tag_line: if kind == Some(TagKind::Paragraph) && text.trim().is_empty() { Some(number) } else { None },
            });
            let (text, columns) = blank_directives(&text, &columns);
            seg.pieces.push(Piece { line: number, text, columns });
        }
        close_plain(&mut segment, &mut result);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::comments::extract::comments_of;

    #[test]
    fn mark_code_handles_fences_and_prompts() -> Result<(), Box<dyn std::error::Error>> {
        let src = "# ```\n# let x = 1;\n# ```\n# >>> 1 + 1\n# Normal prose.\n";
        let mut comments = comments_of("a.py", src).ok_or("missing python comments")?;
        mark_code(&mut comments, &HashSet::new());
        assert!(comments[&1].code);
        assert!(comments[&2].code);
        assert!(comments[&3].code);
        assert!(comments[&4].code);
        assert!(!comments[&5].code);
        Ok(())
    }

    #[test]
    fn blocks_splits_on_after_code_unless_open_block_comment() {
        let lines = vec!["int a; /* open".to_string(), " * continued */".to_string(), "// line".to_string()];
        let mut comments = BTreeMap::new();
        comments.insert(
            1,
            Comment { text: "open".to_string(), marker: "/*".to_string(), code: false, after_code: true, column: 7 },
        );
        comments.insert(
            2,
            Comment {
                text: "continued".to_string(),
                marker: "/*".to_string(),
                code: false,
                after_code: false,
                column: 0,
            },
        );
        comments.insert(
            3,
            Comment { text: "line".to_string(), marker: "//".to_string(), code: false, after_code: false, column: 0 },
        );
        assert_eq!(blocks(&lines, &comments, Some(Language::C), None), vec![vec![1, 2], vec![3]]);
    }

    #[test]
    fn classify_separates_aligned_banners_and_prose() -> Result<(), Box<dyn std::error::Error>> {
        let src = "# Heading.\n#   aligned   col\n# =====\n# Prose line.\n";
        let lines: Vec<String> = src.lines().map(ToString::to_string).collect();
        let comments = comments_of("a.py", src).ok_or("missing python comments")?;
        let classified =
            classify(&lines, &comments, &HashSet::new(), &Tags::default(), Some(Language::Python), DocStyle::default());
        assert_eq!(classified.not_prose.get(&2), Some(&NotProseReason::Aligned));
        assert_eq!(classified.not_prose.get(&3), Some(&NotProseReason::Banner));
        assert_eq!(classified.segments.len(), 2);
        assert_eq!(classified.segments[0].text(), "Heading.");
        assert_eq!(classified.segments[1].text(), "Prose line.");
        Ok(())
    }

    #[test]
    fn own_code_lines_and_doxygen_and_docstrings_classify_properly() -> Result<(), Box<dyn std::error::Error>> {
        let cpp = "/// Summary.\n/// ```\n/// int a = 1;\n/// ```\nint f();\n";
        let cpp_lines: Vec<String> = cpp.lines().map(ToString::to_string).collect();
        let cpp_comments = comments_of("a.cpp", cpp).ok_or("missing C++ comments")?;
        let style = DocStyle::default();
        let own = own_code_lines(&cpp_lines, &cpp_comments, Some(Language::Cpp), style);
        assert_eq!(own, HashSet::from([1, 2, 3, 4]));
        let cpp_classified =
            classify(&cpp_lines, &cpp_comments, &HashSet::new(), &Tags::default(), Some(Language::Cpp), style);
        assert_eq!(cpp_classified.not_prose.get(&2), Some(&NotProseReason::Code));
        assert_eq!(cpp_classified.not_prose.get(&3), Some(&NotProseReason::Code));
        assert_eq!(cpp_classified.not_prose.get(&4), Some(&NotProseReason::Code));
        assert_eq!(cpp_classified.segments.len(), 1);
        assert_eq!(cpp_classified.segments[0].text(), "Summary.");

        let py = "def f():\n    \"\"\"Summary.\n\n    Args:\n        x: Value here.\n    \"\"\"\n";
        let py_lines: Vec<String> = py.lines().map(ToString::to_string).collect();
        let py_comments = comments_of("a.py", py).ok_or("missing python comments")?;
        let py_own = own_code_lines(&py_lines, &py_comments, Some(Language::Python), style);
        assert!(py_own.is_empty());
        let py_classified =
            classify(&py_lines, &py_comments, &HashSet::new(), &Tags::default(), Some(Language::Python), style);
        assert_eq!(py_classified.not_prose.get(&4), Some(&NotProseReason::Markup));
        assert_eq!(py_classified.segments.len(), 2);
        assert_eq!(py_classified.segments[0].text(), "Summary.");
        assert_eq!(py_classified.segments[1].text(), "Value here.");
        Ok(())
    }

    #[test]
    fn blank_directives_preserves_unicode_columns() -> Result<(), Box<dyn std::error::Error>> {
        let src = "# Keep `café` noqa: E501 here.\n";
        let lines: Vec<String> = src.lines().map(ToString::to_string).collect();
        let comments = comments_of("a.py", src).ok_or("missing python comments")?;
        let classified =
            classify(&lines, &comments, &HashSet::new(), &Tags::default(), Some(Language::Python), DocStyle::default());
        assert_eq!(classified.segments.len(), 1);
        assert_eq!(classified.segments[0].pieces[0].text, "Keep `café`            here.");
        assert_eq!(classified.segments[0].pieces[0].columns.len(), classified.segments[0].pieces[0].text.len());
        Ok(())
    }

    #[test]
    fn code_after_close_reads_the_first_closing_line_at_or_after_the_line() {
        let text: Vec<String> = ["/* a", "b", "c */ int x;", "d */", "e"].iter().map(ToString::to_string).collect();
        let lines = SourceLines::new(&text);
        assert_eq!(lines.close_from, [2, 2, 2, 3, 5, 5]);
        assert!(code_after_close(&lines, 1, 0));
        assert!(code_after_close(&lines, 2, 0));
        assert!(code_after_close(&lines, 3, 0));
        assert!(!code_after_close(&lines, 4, 0));
        assert!(!code_after_close(&lines, 5, 0));
        assert!(!code_after_close(&lines, 9, 0));
        assert!(code_after_close(&lines, 3, 1));
    }
}
