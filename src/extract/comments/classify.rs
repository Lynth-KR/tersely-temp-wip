// SPDX-License-Identifier: MIT
//! This module classifies comment lines into prose segments and non-prose reasons.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::LazyLock;

use regex::Regex;

use crate::extract::comments::doc_formats::commonmark::indent_of;
use crate::extract::comments::doc_formats::{DocFormat, DocStyle, Role, Row, block_joins, reader_for};
use crate::extract::comments::extract::{Comment, Language, group_runs, is_banner, is_c_block};
use crate::extract::comments::ignores::align;
use crate::extract::document::{Piece, Segment, Tag, places_of};
use crate::extract::text::{
    TagKind, Tags, blank_spans, directive_find_first, directive_find_ranges, directive_match_start,
    directive_strip_all, is_code_like, is_license, is_list_item, is_tool_marker, tag_of,
};

/// This is the reason why the classifier skips a comment line from prose checks.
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

/// These are the prose segments extracted from comments, along with the reasons for skipped lines.
#[derive(Clone, Debug, Default)]
pub(crate) struct Classified {
    pub(crate) segments: Vec<Segment>,
    pub(crate) not_prose: BTreeMap<usize, NotProseReason>,
}

static CLOSING_CODE_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::extract::compile_regex(r"\A\s*(?:\}[\s;,)]*|#\s*(?:endif|else)\b.*)\z"));

static PINNED_RE: LazyLock<Regex> = LazyLock::new(|| crate::extract::compile_regex(r"\b[0-9a-f]{40}\s*\z"));

static VERSION_RE: LazyLock<Regex> = LazyLock::new(|| crate::extract::compile_regex(r"\Av?\d+(?:\.\d+)*\S*\z"));

/// These are the source lines of a file, with the first line at or after each line that holds `*/`.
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

/// These are the fields of a comment line that decide why it is not prose.
/// The struct borrows them so that a changed text costs no clone.
struct Reading<'a> {
    text: &'a str,
    marker: &'a str,
    code: bool,
    after_code: Option<usize>,
}

impl<'a> From<&'a Comment> for Reading<'a> {
    fn from(comment: &'a Comment) -> Self {
        Self { text: &comment.text, marker: &comment.marker, code: comment.code, after_code: comment.after_code }
    }
}

fn tool_label(lines: &SourceLines<'_>, number: usize, comment: &Reading<'_>, column: usize) -> bool {
    let Some(line) = lines.get(number.saturating_sub(1)) else {
        return false;
    };
    let code = &line[..column];
    if is_tool_marker(comment.text) || CLOSING_CODE_RE.is_match(code) {
        return true;
    }
    if PINNED_RE.is_match(code.trim_end()) && VERSION_RE.is_match(comment.text.trim()) {
        return true;
    }
    is_c_block(comment.marker) && code_after_close(lines, number, column)
}

/// This is a tag or a linter directive that starts a row, with the text after it.
struct TagSplit<'a> {
    kind: TagKind,
    /// This is the text after the tag, which is a suffix of the row.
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
        if comment.is_docstring() || own.contains(&number) {
            previous = None;
            continue;
        }
        if previous.is_none_or(|prev| prev + 1 != number)
            || comment.marker != previous_marker
            || comment.after_code.is_some()
        {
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

pub(crate) fn dedent_pieces(pieces: Vec<Piece>, skip: usize) -> Vec<Piece> {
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
    if !comment.is_c_block() {
        return false;
    }
    let Some(line) = number.checked_sub(1).and_then(|i| lines.get(i)) else {
        return false;
    };
    !line.get(comment.after_code.unwrap_or(0) + 2..).unwrap_or_default().contains("*/")
}

/// Groups consecutive comment lines into blocks according to markers and joining rules.
pub(crate) fn blocks(
    lines: &[String],
    comments: &BTreeMap<usize, Comment>,
    language: Option<Language>,
    style: Option<DocStyle>,
) -> Vec<Vec<usize>> {
    group_runs(comments, |first, (last, previous), comment| {
        comment.after_code.is_none()
            && (previous.marker == comment.marker
                || style.is_some_and(|st| block_joins(language, &first.marker, &comment.marker, st)))
            && (previous.after_code.is_none() || still_open(lines, last, previous))
    })
}

fn text_of(lines: &[String], number: usize, comment: &Comment) -> (String, Vec<Option<u32>>) {
    let line = lines.get(number - 1).map_or("", String::as_str);
    // `align` searches from the start of the line, so in `// //` it finds the text inside the marker.
    if !comment.is_block() && comment.after_code.is_none() {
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
    let columns = align(&comment.text, line, comment.after_code.unwrap_or(0));
    if comment.after_code.is_some() {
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
    directives: &BTreeSet<usize>,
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
    if is_tool_marker(text) || comment.after_code.is_some_and(|column| tool_label(lines, number, comment, column)) {
        return Some(NotProseReason::Tool);
    }
    if is_c_block(comment.marker) && comment.after_code.is_none() && code_after_close(lines, number, 0) {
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
/// A text with no directive comes back as it is.
fn blank_directives(text: String, columns: Vec<Option<u32>>) -> (String, Vec<Option<u32>>) {
    let ranges = directive_find_ranges(&blank_spans(&text));
    if ranges.is_empty() {
        return (text, columns);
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

/// Returns how a tag begins a segment whose first line is `number` with the prose `text`.
fn tag_of_segment(tagged: bool, text: &str, number: usize) -> Tag {
    match (tagged, text.trim().is_empty()) {
        (false, _) => Tag::None,
        (true, false) => Tag::Paragraph,
        (true, true) => Tag::Header(number),
    }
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
            // The first piece after a tag has no indent, so it does not count for the shared indent of the later rows.
            seg.pieces = dedent_pieces(seg.pieces, usize::from(cut));
        }
        result.segments.push(seg);
    }
    blanks.clear();
}

struct RowContext<'a> {
    lines: &'a SourceLines<'a>,
    comments: &'a BTreeMap<usize, Comment>,
    directives: &'a BTreeSet<usize>,
    tags: &'a Tags,
    format: &'static dyn DocFormat,
    style: DocStyle,
}

struct RowAnalysis<'a> {
    text: Cow<'a, str>,
    columns: Cow<'a, [Option<u32>]>,
    reason: Option<NotProseReason>,
    kind: Option<TagKind>,
    /// This is the byte offset in `text` where the text after a paragraph tag starts.
    rest_byte: usize,
}

fn build_rows(ctx: &RowContext<'_>, block: &[usize]) -> Vec<Row> {
    let mut texts = ctx.format.source_text(ctx.lines, ctx.comments, block).map(Vec::into_iter);
    let mut rows: Vec<Row> = block
        .iter()
        .map(|&number| {
            let comment = &ctx.comments[&number];
            let (text, columns) =
                texts.as_mut().and_then(Iterator::next).unwrap_or_else(|| text_of(ctx.lines, number, comment));
            Row::new(number, text, columns, &comment.marker)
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

fn analyze_row<'a>(ctx: &RowContext<'_>, row: &'a Row, in_item: bool, in_tag: bool) -> RowAnalysis<'a> {
    let comment = &ctx.comments[&row.number];
    let (prose, places) = row.apply_start();
    let mut text = Cow::Borrowed(prose);
    let mut columns = Cow::Borrowed(places);
    if !matches!(row.role, Some(Role::Markup | Role::Code))
        && let Some((cleaned, kept)) = ctx.format.clean(prose, places)
    {
        text = Cow::Owned(cleaned);
        columns = Cow::Owned(kept);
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
        };
        reason = reason_of(ctx.lines, row.number, &adjusted, ctx.directives);
        let row_indent = indent_of(&row.text);
        if reason.is_none() && row.role.is_none() && row_indent > 0 && comment.after_code.is_none() {
            // THE IMPLEMENTATION BELOW IS NON-OBVIOUS AND NEEDS A COMMENT EXPLAINING THE RATIONALE.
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
    let plain = ctx.format.is_plain();

    for row in &rows {
        if row.blank() && !plain {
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
        if row.blank() {
            in_item = false;
            in_tag = false;
        }
        if (analysis.kind == Some(TagKind::Paragraph) || tagged) && !(plain && indent_of(&text) > 0) {
            in_item = is_list_item(&text);
            in_tag = true;
        } else if !text.trim().is_empty() && indent_of(&text) == 0 {
            let item = is_list_item(&text);
            in_item = item || in_item;
            in_tag = in_tag && !item;
        }

        if analysis.kind == Some(TagKind::Paragraph) {
            text = match text {
                Cow::Borrowed(whole) => Cow::Borrowed(&whole[analysis.rest_byte..]),
                Cow::Owned(mut whole) => {
                    whole.drain(..analysis.rest_byte);
                    Cow::Owned(whole)
                }
            };
            columns = match columns {
                Cow::Borrowed(whole) => Cow::Borrowed(&whole[analysis.rest_byte..]),
                Cow::Owned(mut whole) => {
                    whole.drain(..analysis.rest_byte);
                    Cow::Owned(whole)
                }
            };
            begin = true;
            tagged = true;
            inside = true;
        }
        if begin {
            close_rows(&mut segment, &mut blanks, ctx.format.dedent(), cut, result);
        }
        if segment.is_none() {
            cut = inside;
            segment = Some(Segment { pieces: Vec::new(), tag: tag_of_segment(tagged, &text, row.number) });
        } else if let Some(seg) = segment.as_mut() {
            seg.pieces.append(&mut blanks);
        }
        blanks.clear();
        if let Some(seg) = segment.as_mut() {
            let (text, columns) = blank_directives(text.into_owned(), columns.into_owned());
            seg.pieces.push(Piece { line: row.number, text, columns });
        }
    }
    close_rows(&mut segment, &mut blanks, ctx.format.dedent(), cut, result);
}

/// This is the reader of the comments that no doc format claims, and it decides no row and cleans no text.
struct PlainComment;

impl DocFormat for PlainComment {
    fn languages(&self) -> &'static [Language] {
        &[]
    }

    fn markers(&self) -> &'static [&'static str] {
        &[]
    }

    fn own_code(&self) -> bool {
        false
    }

    fn is_plain(&self) -> bool {
        true
    }

    fn name(&self) -> &'static str {
        "comment"
    }

    fn read(&self, _rows: &mut [Row], _tags: &Tags, _style: DocStyle) {}
}

/// Classifies the comments of a file into prose `Segment` values and `not_prose` line reasons.
/// Returns the reader of `block`, or the reader of plain comments when no doc format claims it.
fn format_of(
    lines: &SourceLines<'_>,
    comments: &BTreeMap<usize, Comment>,
    block: &[usize],
    language: Option<Language>,
    style: DocStyle,
) -> &'static dyn DocFormat {
    let first_marker = &comments[&block[0]].marker;
    reader_for(language, first_marker, style, lines, block).unwrap_or(&PlainComment)
}

pub(crate) fn classify(
    lines: &[String],
    comments: &BTreeMap<usize, Comment>,
    directives: &BTreeSet<usize>,
    tags: &Tags,
    language: Option<Language>,
    style: DocStyle,
) -> Classified {
    let mut result = Classified::default();
    let lines = &SourceLines::new(lines);
    for block in blocks(lines, comments, language, Some(style)) {
        let format = format_of(lines, comments, &block, language, style);
        let ctx = RowContext { lines, comments, directives, tags, format, style };
        classify_rows(&ctx, &block, &mut result);
    }
    result
}

/// This struct is a row of a comment block as its reader read it, with the block and the reader.
pub(crate) struct ReadRow {
    /// This is the index of the block among the comment blocks of the file.
    pub(crate) block: usize,
    pub(crate) format: &'static str,
    pub(crate) row: Row,
}

/// Returns each row of each comment block as the reader of the block read it, which `classify` reads the same way.
pub(crate) fn read_rows(
    lines: &[String],
    comments: &BTreeMap<usize, Comment>,
    directives: &BTreeSet<usize>,
    tags: &Tags,
    language: Option<Language>,
    style: DocStyle,
) -> Vec<ReadRow> {
    let lines = &SourceLines::new(lines);
    let mut found = Vec::new();
    for (index, block) in blocks(lines, comments, language, Some(style)).into_iter().enumerate() {
        let format = format_of(lines, comments, &block, language, style);
        let ctx = RowContext { lines, comments, directives, tags, format, style };
        let name = format.name();
        found.extend(build_rows(&ctx, &block).into_iter().map(|row| ReadRow { block: index, format: name, row }));
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extract::comments::extract::comments_of;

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
            Comment { text: "open".to_string(), marker: "/*".to_string(), code: false, after_code: Some(7) },
        );
        comments.insert(
            2,
            Comment { text: "continued".to_string(), marker: "/*".to_string(), code: false, after_code: None },
        );
        comments
            .insert(3, Comment { text: "line".to_string(), marker: "//".to_string(), code: false, after_code: None });
        assert_eq!(blocks(&lines, &comments, Some(Language::C), None), vec![vec![1, 2], vec![3]]);
    }

    #[test]
    fn classify_separates_aligned_banners_and_prose() -> Result<(), Box<dyn std::error::Error>> {
        let src = "# Heading.\n#   aligned   col\n# =====\n# Prose line.\n";
        let lines: Vec<String> = src.lines().map(ToString::to_string).collect();
        let comments = comments_of("a.py", src).ok_or("missing python comments")?;
        let classified = classify(
            &lines,
            &comments,
            &BTreeSet::new(),
            &Tags::default(),
            Some(Language::Python),
            DocStyle::default(),
        );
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
            classify(&cpp_lines, &cpp_comments, &BTreeSet::new(), &Tags::default(), Some(Language::Cpp), style);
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
            classify(&py_lines, &py_comments, &BTreeSet::new(), &Tags::default(), Some(Language::Python), style);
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
        let classified = classify(
            &lines,
            &comments,
            &BTreeSet::new(),
            &Tags::default(),
            Some(Language::Python),
            DocStyle::default(),
        );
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
