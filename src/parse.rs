// SPDX-License-Identifier: MIT
//! The parse layer of Tersely reads a file into the prose that the rules check.
//! `parse/README.md` describes the pipeline order and design boundaries.

mod comment_layer;
mod doc_comments;
mod document;
mod extract;
mod formats;
mod ignores;
#[cfg(test)]
mod invariant;
mod ir;
mod judge;
mod kind;
mod language;
mod line_opening;
mod markdown;
mod nesting;
mod parsed;
mod plain_comments;
mod pytext;
mod rst;
mod tool_directives;

pub(crate) use doc_comments::docstring::Style as DocstringStyle;
pub(crate) use doc_comments::table::{
    FORMATS, Format as DocFormat, KEYS, TagConvention, TagHandling, format as doc_format_named,
};
use doc_comments::{DOCC, DirectiveSyntax, Format, ReaderDispatch};
pub(crate) use doc_comments::{DocTags, ProjectTags};
pub(crate) use formats::{
    CustomDocFormat, CustomDocFormatError, DocFormatByLanguage, DocFormatEntry, LayerTags, NONE_VALUE, TagsByLanguage,
    builtin_bindings_of,
};
/// These functions report whether a format reads a name of a tag itself, for the check of the tags of a project.
pub(crate) mod reads {
    pub(crate) use super::doc_comments::docstring::google_reads as google;
    pub(crate) use super::doc_comments::docstring::griffe_google_reads as griffe_google;
}
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::sync::{Arc, LazyLock};

use regex::Regex;

use crate::outcome::diagnostic::{Finding, Severity};
use crate::text::position::{ByteInLine, ByteOffset, CharColumn, CharCount, LineNumber};
pub(crate) use comment_layer::{Annotation, AnnotationSeparator, Directive, DirectivePlacement};
use extract::{Comment, Cut, GoContext, Split, comments_with, go_context};
pub(crate) use extract::{CommentForm, CommentKind, CustomMarkerError};
use ignores::MaskedDocument;
pub(crate) use ignores::{Pattern as IgnorePattern, compile as compile_ignore_patterns};
pub(crate) use ir::blocks::Syntax;
pub(crate) use ir::blocks::{CodeMark, Skip};
use ir::blocks::{Kind, ReaderOutput};
#[cfg(test)]
pub(crate) use ir::map::places_on_line;
pub(crate) use ir::map::{HtmlTag, RawLine};
pub(crate) use ir::map::{Place, ProseMap, Scope, Span, Tag, Unit, UnitBytes};
#[cfg(test)]
pub(crate) use ir::sentences::sentences;
use ir::units::{Decisions, LineDecision, units};
pub(crate) use judge::{JUDGMENT_RULES, ShapeRun, time_shapes};
use nesting::NestingOverflow;

/// This struct contains the settings of the project that the parse layer reads.
/// The parse layer is below the configuration, so the caller fills this struct from the configuration.
pub(crate) struct Settings<'a> {
    pub(crate) block_ignores: &'a [IgnorePattern],
    pub(crate) token_ignores: &'a [IgnorePattern],
    /// These are the top-level `line-tags` and `paragraph-tags`, which the comment layer reads in a plain comment and
    /// the readers of documents read.
    pub(crate) tags: &'a Tags,
    /// These are the same tags with the notes of `go/doc`, which the comment layer reads in the plain comments of a Go
    /// file.
    pub(crate) go_tags: &'a Tags,
    /// These are the names that the project adds to each doc format, which its reader reads.
    pub(crate) doc_tags: &'a DocTags,
    /// This is the doc format of each language that the project names in `[doc-formats]`.
    pub(crate) formats: &'a DocFormatByLanguage,
    /// These are the tags that the comment layer applies inside the doc comments of each language.
    pub(crate) tags_by_language: &'a TagsByLanguage,
    /// This is the role that `[rst] default-role` declares for text in one pair of backquotes with no role.
    pub(crate) rst_default_role: Option<&'a str>,
    /// This is false when the check ignores the directives of Tersely, so a `tersely-not` disables no judgment.
    pub(crate) use_directives: bool,
}

pub(crate) use extract::{code_lines, parse_code};
pub(crate) use kind::{FileKind, Reading, comment_language_ids, shebang_extension};
pub(crate) use language::Language;
#[cfg(test)]
pub(crate) use language::LineCommentKind;
use line_opening::DIRECTIVE_HEAD;
pub(crate) use line_opening::{Tags, is_license};
pub(crate) use markdown::shape::shape;
pub(crate) use parsed::{CommentShape, OverriddenJudgments, Parsed, ShapeLine, ToolException};

/// Reports whether `bytes` are a binary file, which no reader accepts.
/// The heuristic is the one of Git: a NUL byte marks a binary file, also under the name of a document or of code.
/// Git reads only the first 8,000 bytes, and this function reads every byte.
pub(crate) fn is_binary(bytes: &[u8]) -> bool {
    bytes.contains(&0)
}

/// Checks that a text of `len` bytes fits the `u32` of a place, for each line number and each byte offset.
/// A text that does not fit is an error that names `path`.
pub(crate) fn ensure_placeable(path: &str, len: usize) -> crate::outcome::error::Result<()> {
    if u32::try_from(len).is_ok() {
        Ok(())
    } else {
        Err(crate::outcome::error::Error::Io {
            context: path.to_string(),
            source: std::io::Error::new(std::io::ErrorKind::InvalidData, "file is larger than 4 GiB"),
        })
    }
}

/// This is one result of `read_comments`.
/// It contains the indices of the comments that one reader reads as one text, their output, and the comment-layer tags.
struct CommentRead<'a> {
    comment_indices: Vec<usize>,
    output: ReaderOutput,
    tags: &'a Tags,
}

struct CommentReads<'a> {
    reads: Vec<CommentRead<'a>>,
    overridden_judgments: OverriddenJudgments,
}

/// This regex matches a directive of Tersely in an HTML comment of Markdown, and captures its text from `tersely`.
static MARKDOWN_DIRECTIVE_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::compile_regex(&format!(r"\A\s*<!--\s*({DIRECTIVE_HEAD}.*?)\s*-->\s*\z")));

/// This regex matches a directive of Tersely in the text of a comment of reStructuredText.
/// It captures the text of the directive from `tersely`.
static RST_DIRECTIVE_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::compile_regex(&format!(r"\A\s*({DIRECTIVE_HEAD}.*?)\s*\z")));

/// This regex matches an inline HTML-comment directive at the end of a document line or a comment line with no closer.
/// It also matches the backslash of a hard line break of Markdown, which follows the directive.
static TRAILING_DIRECTIVE_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::compile_regex(&format!(r"\s*<!--\s*{DIRECTIVE_HEAD}.*?-->\s*\\?\s*\z")));

/// This regex matches an inline HTML-comment directive before a block comment closer or a docstring closer.
/// Its capture retains the blanks before the directive.
static TRAILING_DIRECTIVE_BEFORE_CLOSER_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::compile_regex(&format!(r"(\s*<!--\s*{DIRECTIVE_HEAD}.*?-->)\s*\z")));

/// This enum states whether comment closing syntax follows the uncommented text on the line of a directive.
#[derive(Clone, Copy)]
enum TrailingCloser {
    Absent,
    Present,
}

/// Returns the source-line byte range of a trailing HTML-comment directive in `text`, which starts at `text_start`.
fn trailing_directive_range(text: &str, text_start: ByteInLine, closer: TrailingCloser) -> Option<Range<ByteInLine>> {
    let directive_match = match closer {
        TrailingCloser::Absent => TRAILING_DIRECTIVE_RE.find(text)?,
        TrailingCloser::Present => TRAILING_DIRECTIVE_BEFORE_CLOSER_RE.captures(text)?.get(1)?,
    };
    Some((text_start + directive_match.start())..(text_start + directive_match.end()))
}

/// Returns the line number of each byte of prose or of masked code in `output`.
fn prose_or_masked_line_numbers(output: &ReaderOutput) -> impl Iterator<Item = LineNumber> {
    output
        .blocks
        .iter()
        .flat_map(|block| &block.runs)
        .filter(|run| matches!(run.kind, Kind::Prose | Kind::Masked))
        .flat_map(|run| run.places.iter().flatten().map(|place| place.line))
}

/// Returns every line number on which `output` records prose, masked code or a skipped non-prose block.
fn content_line_numbers(output: &ReaderOutput) -> BTreeSet<LineNumber> {
    prose_or_masked_line_numbers(output).chain(output.skips.keys().copied()).collect()
}

fn document_directive_placement(
    source_lines: &[&str],
    content_line_numbers: &BTreeSet<LineNumber>,
    number: LineNumber,
) -> DirectivePlacement {
    if !content_line_numbers.contains(&number) {
        return DirectivePlacement::Standalone;
    }
    let line = source_lines.get(number.index()).map_or("", |raw| raw.strip_suffix('\r').unwrap_or(raw));
    DirectivePlacement::Inline {
        trailing_range: trailing_directive_range(line, ByteInLine::ZERO, TrailingCloser::Absent),
    }
}

/// Returns the placement of a markup directive on `number` inside `group`, using each line's uncommented bounds.
fn comment_directive_placement(
    group: &[&Comment],
    content_line_numbers: &BTreeSet<LineNumber>,
    number: LineNumber,
    directive_text: &str,
) -> DirectivePlacement {
    if !content_line_numbers.contains(&number) {
        return DirectivePlacement::Standalone;
    }
    let mut matching_lines =
        group.iter().flat_map(|comment| &comment.lines).filter(|comment_line| comment_line.number == number);
    let comment_line = matching_lines
        .clone()
        .find(|comment_line| comment_line.uncommented_text().contains(directive_text))
        // The text of a directive can start on the line below its `<!--`, so no comment line at `number` contains it.
        // The line at `number` contains prose, so the directive is inline all the same.
        .or_else(|| matching_lines.next());
    let Some(comment_line) = comment_line else {
        return DirectivePlacement::Standalone;
    };
    let uncommented_range = comment_line.source_range_of(&comment_line.uncommented);
    let closer =
        if uncommented_range.end < comment_line.end() { TrailingCloser::Present } else { TrailingCloser::Absent };
    DirectivePlacement::Inline {
        trailing_range: trailing_directive_range(comment_line.uncommented_text(), uncommented_range.start, closer),
    }
}

/// Returns the directives of Tersely in `markup`, the markup of each line that a reader produced.
/// `directive_pattern` finds the directive in a piece of markup and captures its text from `tersely`.
/// `placement` determines whether each directive occupies its own line or follows prose on its line.
fn directives_of(
    markup: &BTreeMap<LineNumber, Vec<String>>,
    directive_pattern: &Regex,
    placement: impl Fn(LineNumber, &str) -> DirectivePlacement,
) -> Vec<Directive> {
    let mut directives = Vec::new();
    for (&number, pieces) in markup {
        for piece in pieces {
            let Some(directive_match) = directive_pattern.captures(piece).and_then(|captures| captures.get(1)) else {
                continue;
            };
            let text = directive_match.as_str().trim().to_string();
            let directive_placement = placement(number, &text);
            directives.push(Directive { number, text, placement: directive_placement });
        }
    }
    directives
}

/// Returns the directives in `markup` that open a line of `group` with `tersely-`, such as one below `@since 1.2`.
/// The comment layer reads such a directive in prose, but no prose contains a line of the value of a tag.
/// A name such as `tersely-bot` can be a value on the line of its tag, so the source line must open with `tersely-`.
fn line_directives_of(group: &[&Comment], markup: &BTreeMap<LineNumber, Vec<String>>) -> Vec<Directive> {
    let mut directives = Vec::new();
    for line in group.iter().flat_map(|comment| &comment.lines) {
        // The value can be in a block quote.
        let text = line.uncommented_text().trim_start_matches([' ', '\t', '>']).trim_end();
        let is_in_markup = markup
            .get(&line.number)
            .is_some_and(|pieces| pieces.iter().any(|piece| line_opening::opens_with_directive(piece.trim_start())));
        if is_in_markup && line_opening::opens_with_directive(text) {
            directives.push(Directive::standalone(line.number, text.to_string()));
        }
    }
    directives
}

/// Returns the pattern of a directive in the comment syntax of the format that reads the doc comment `comment`.
/// Markdown and XML have `<!-- tersely-… -->`, and reStructuredText has a comment `.. tersely-…`.
/// It returns `None` for a plain comment and for a format with no comment syntax.
/// Autodoc of Zig is such a format, and it reads no HTML.
/// The readers of Javadoc and Doxygen produce no directive of this kind.
fn directive_pattern(comment: &Comment, formats: &DocFormatByLanguage) -> Option<&'static Regex> {
    match doc_format(comment, formats)?.directive_syntax {
        DirectiveSyntax::None => None,
        DirectiveSyntax::Markdown => Some(&MARKDOWN_DIRECTIVE_RE),
        DirectiveSyntax::Rst => Some(&RST_DIRECTIVE_RE),
    }
}

/// Returns the doc format that reads the doc comment `comment`.
/// It returns `None` for a plain comment, and for a doc comment of a kind whose format the project does not name.
/// The kind is that of the part that contains the comment, such as the TypeScript of a component of Svelte.
fn doc_format(comment: &Comment, formats: &DocFormatByLanguage) -> Option<&'static Format> {
    if comment.kind != CommentKind::Doc {
        return None;
    }
    formats.format_of(comment.code_kind?)
}

/// Returns each comment of `text`, the source of the file `path` of the kind `kind`.
/// Each comment is the number and the text of each of its lines.
/// The text of a line is its uncommented text, without the blanks at its ends.
/// A comment is a block comment, a docstring, or a run of line comments, as `extract::Comment` describes.
/// The doc formats `formats` decide which comments are doc comments, and which strings of a Python file are docstrings.
/// It returns `None` when Tersely reads no comments of such a file.
pub(crate) fn uncommented_texts_of_each_comment(
    path: &str,
    kind: FileKind,
    text: &str,
    formats: &DocFormatByLanguage,
) -> Option<Vec<Vec<(LineNumber, String)>>> {
    let comments = comments_with(path, kind, text, &formats.doc_syntax_by_language())?;
    Some(
        comments
            .iter()
            .map(|comment| {
                comment.lines.iter().map(|line| (line.number, line.uncommented_text().trim().to_string())).collect()
            })
            .collect(),
    )
}

/// Returns what the parse layer produces for `text`, the source of the file `path` of the kind `kind`.
/// It returns `None` for a generated Go file.
/// `kind` decides the format and the language.
/// `path` decides the facts that its name states, such as that a Go file is a test.
/// `settings` supplies the tags of the project, the patterns to ignore and what the project adds to doc formats.
pub(crate) fn parse(path: &str, kind: FileKind, text: &str, settings: &Settings<'_>) -> Option<Parsed> {
    let (block_ignores, token_ignores, tags) = (settings.block_ignores, settings.token_ignores, settings.tags);
    let source_lines: Vec<&str> = text.lines().collect();
    if kind.reading == Reading::Markdown {
        let masked_document = ignores::apply_to_document(text, block_ignores, token_ignores);
        let mut output = read_markdown(path, text, &masked_document, settings);
        output.include_blanked_text(&masked_document.blanked_ranges_by_line(text));
        output.apply_masked_ranges(&masked_document.masked_ranges_by_line, &source_lines);
        #[cfg(test)]
        invariant::enforce(if document::is_docc_article(path) { "docc" } else { "markdown" }, text, &output);
        let mut parsed = parse_document(output, text, &MARKDOWN_DIRECTIVE_RE, CodeMark::Backticks);
        add_reasons(&mut parsed, text);
        #[cfg(test)]
        invariant::enforce_map(text, &parsed.prose, &BTreeSet::new());
        return Some(parsed);
    }
    if kind.reading == Reading::Rst {
        let masked_document = ignores::apply_to_document(text, block_ignores, token_ignores);
        let mut output = rst::read_document_without(
            &masked_document.text,
            &masked_document.blanked_ranges,
            tags,
            settings.rst_default_role,
        );
        output.include_blanked_text(&masked_document.blanked_ranges_by_line(text));
        output.apply_masked_ranges(&masked_document.masked_ranges_by_line, &source_lines);
        #[cfg(test)]
        invariant::enforce("restructuredtext", text, &output);
        let mut parsed = parse_document(output, text, &RST_DIRECTIVE_RE, CodeMark::DoubleBackticks);
        add_reasons(&mut parsed, text);
        #[cfg(test)]
        invariant::enforce_map(text, &parsed.prose, &BTreeSet::new());
        return Some(parsed);
    }
    let extract::Extraction { mut comments, unreasoned_lint_attributes, has_unparsed_syntax } =
        extract::extract(path, kind, text, &settings.formats.doc_syntax_by_language())?;
    // A generator wrote the comments of a generated file, so an author cannot fix them.
    // So the file has no prose to check.
    // Tersely handles the file like a file of a kind that no reader accepts, and the check of the file finds nothing.
    if kind.language() == Some(Language::Go) && plain_comments::go::is_generated(text, &comments) {
        return None;
    }
    let ignored_ranges = ignores::apply_to_comments(&mut comments, block_ignores, token_ignores);
    let tool_directives = tool_directives::read(text, &comments, kind);
    let comment_reads = read_comments(path, kind, text, &comments, settings, &tool_directives);
    let mut parsed = Parsed {
        unreasoned_lint_attributes,
        has_unparsed_syntax,
        overridden_judgments: comment_reads.overridden_judgments,
        ..Parsed::default()
    };
    for CommentRead { comment_indices, mut output, tags: layer_tags } in comment_reads.reads {
        output.include_blanked_text(&ignored_ranges.blanked_ranges_by_line);
        output.apply_masked_ranges(&ignored_ranges.masked_ranges_by_line, &source_lines);
        output.remove_code_skips_of_prose_lines();
        let group: Vec<&Comment> = comment_indices.iter().map(|&index| &comments[index]).collect();
        #[cfg(test)]
        invariant::enforce(invariant::reader_of(group[0], settings), text, &output);
        let layer = comment_layer::decide(&group, &output, layer_tags, &tool_directives);
        let code_mark =
            doc_format(group[0], settings.formats).map_or(Some(CodeMark::Backticks), |format| format.code_mark);
        parsed.prose.append(units(&output, &layer.decisions(code_mark)));
        parsed.directives.extend(layer.directives);
        parsed.directives.extend(line_directives_of(&group, &output.markup));
        parsed.annotations.extend(layer.annotations);
        if let Some(pattern) = directive_pattern(group[0], settings.formats) {
            let content_line_numbers = content_line_numbers(&output);
            parsed.directives.extend(directives_of(&output.markup, pattern, |number, directive_text| {
                comment_directive_placement(&group, &content_line_numbers, number, directive_text)
            }));
        }
        parsed.skips.extend(output.skips);
        parsed.findings.extend(output.findings);
    }
    parsed.prose.sort_units();
    for (line_number, directives) in tool_directives {
        // An exception in a code example, such as a `NOLINT` in a fence, suppresses nothing, so it needs no reason.
        if parsed.skips.get(&line_number) != Some(&Skip::Code) {
            parsed.tool_directive_lines.insert(line_number);
            let reasons = directives.iter().filter(|matched| matched.treatment == tool_directives::Treatment::Reason);
            if let Some(first) = reasons.clone().next() {
                let line = source_lines[line_number.index()];
                let mut rest_of_comment = String::new();
                let mut cursor = first.comment_range.start.get();
                for matched in reasons.filter(|matched| matched.comment_range == first.comment_range) {
                    rest_of_comment.push_str(&line[cursor..matched.range.start.get()]);
                    cursor = matched.range.end.get();
                }
                rest_of_comment.push_str(&line[cursor..first.comment_range.end.get()]);
                parsed.exceptions.insert(
                    line_number,
                    ToolException {
                        offset: first.range.start,
                        text: line[first.range.start.get()..first.range.end.get()].to_string(),
                        rest_of_comment,
                    },
                );
            }
        }
    }
    add_reasons(&mut parsed, text);
    parsed.comments = comments.iter().map(shape_of).collect();
    #[cfg(test)]
    invariant::enforce_map(text, &parsed.prose, &invariant::docstring_lines(&comments, settings));
    Some(parsed)
}

/// Returns what `parse` produces for the file `path` of the kind that its name determines.
/// The tests name their files by the path alone.
#[cfg(test)]
pub(crate) fn parse_named(path: &str, text: &str, settings: &Settings<'_>) -> Option<Parsed> {
    parse(path, FileKind::from_name(path)?, text, settings)
}

/// Returns the comments of `text`, the source of `path`, in the order of the source.
/// The name of `path` determines its kind, because the tests name their files by the path alone.
/// It returns `None` when Tersely reads no comments of such a file.
/// Each language uses its first built-in doc format, so Python uses `google`, whose docstrings are those of Sphinx.
#[cfg(test)]
#[must_use]
pub(crate) fn comments_of(path: &str, text: &str) -> Option<Vec<Comment>> {
    comments_with(path, FileKind::from_name(path)?, text, &DocFormatByLanguage::all().doc_syntax_by_language())
}

/// Returns what `comments_with` produces for the file `path` of the kind that its name determines.
/// The tests name their files by the path alone.
#[cfg(test)]
pub(crate) fn comments_with_named(path: &str, text: &str, python: Option<DocstringStyle>) -> Option<Vec<Comment>> {
    let formats = DocFormatByLanguage::with_python_style(python);
    comments_with(path, FileKind::from_name(path)?, text, &formats.doc_syntax_by_language())
}

/// Returns what `debug_prose` produces for the file `path` of the kind that its name determines.
#[cfg(test)]
pub(crate) fn debug_prose_named(path: &str, text: &str, settings: &Settings<'_>) -> Vec<String> {
    FileKind::from_name(path).map(|kind| debug_prose(path, kind, text, settings)).unwrap_or_default()
}

/// Returns what `debug_blocks` produces for the file `path` of the kind that its name determines.
#[cfg(test)]
pub(crate) fn debug_blocks_named(path: &str, text: &str, settings: &Settings<'_>) -> Vec<String> {
    FileKind::from_name(path).map(|kind| debug_blocks(path, kind, text, settings)).unwrap_or_default()
}

/// Returns the blocks of `masked_document`, which is the Markdown file `path` after the ignore patterns ran on it.
/// `text` is the text of that file before the ignore patterns ran on it.
/// DocC reads the articles of a `.docc` folder with its own reader of Markdown.
fn read_markdown(path: &str, text: &str, masked_document: &MaskedDocument, settings: &Settings<'_>) -> ReaderOutput {
    let file_lines: Vec<&str> = text.split('\n').collect();
    if document::is_docc_article(path) {
        let source = document::source(masked_document, settings.tags);
        doc_comments::docc::read_file(source, &file_lines, settings.doc_tags.project_tags_of(DOCC.key))
    } else {
        document::read(masked_document, &file_lines, settings.tags)
    }
}

/// Returns what the parse layer produces for the commit message `text`, which `check-msg` reads after it drops the
/// comments and the trailers.
pub(crate) fn parse_message(text: &str) -> Parsed {
    let output = document::read_message(text).unwrap_or_else(|overflow| {
        nesting::document_output(overflow, &text.split('\n').collect::<Vec<_>>(), "block quotes or lists")
    });
    parse_document(output, text, &MARKDOWN_DIRECTIVE_RE, CodeMark::Backticks)
}

/// This regex matches the head of a directive of Tersely up to its reason: its kind, its rule list and the colon.
static REASON_HEAD_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::compile_regex(&format!(r"\A{DIRECTIVE_HEAD}(?:\[[^\]]*\])?\s*:\s*")));

/// Adds the reason of each directive of Tersely in `parsed` to the prose of `parsed`.
/// Each such reason is a paragraph of GFM on the line of its directive.
/// The reason of a directive of another tool is prose too.
/// A directive covers its own line, so the rules that it names report no finding in its reason.
/// A reason that cites those rules needs no directive of its own.
fn add_reasons(parsed: &mut Parsed, text: &str) {
    let source_lines: Vec<&str> = text.split('\n').collect();
    let mut reasons = ProseMap::default();
    let mut findings = Vec::new();
    for directive in &parsed.directives {
        let Some(line) = source_lines.get(directive.number.index()) else {
            continue;
        };
        let (Some(directive_offset), Some(head)) = (line.find(&directive.text), REASON_HEAD_RE.find(&directive.text))
        else {
            continue;
        };
        let reason = &directive.text[head.end()..];
        let start = ByteInLine::new(directive_offset + head.end());
        let output = document::read_message(reason).unwrap_or_else(|overflow| {
            // The place is relative to the start of the reason, and the finding needs the place in the file.
            let place = overflow.place.map(|place| Place::new(directive.number, start + place.offset.get()));
            nesting::document_output(NestingOverflow { place }, &source_lines, "block quotes or lists")
        });
        findings.extend(output.findings.iter().cloned());
        let lines: BTreeMap<LineNumber, LineDecision> = [(LineNumber::FIRST, LineDecision::default())].into();
        let decisions = Decisions {
            lines: &lines,
            segment_tags: &[Tag::None],
            raw_lines: Arc::new(BTreeMap::new()),
            code_mark: Some(CodeMark::Backticks),
        };
        for unit in units(&output, &decisions).units {
            let mut unit = unit.reason_at(directive.number, start);
            let raw_line = RawLine { text: line[start.get()..].trim_end().to_string(), start };
            unit.raw_lines = Arc::new([(directive.number, raw_line)].into());
            reasons.units.push(unit);
        }
    }
    parsed.findings.extend(findings);
    parsed.prose.append(reasons);
    parsed.prose.sort_units();
}

/// Returns what the parse layer produces for a document, whose reader produced `output` for its text `text`.
/// A document has no comment layer, so each line on which the reader produces prose or code is a line of prose.
/// `directive_pattern` finds a directive of Tersely in the markup of a line.
/// `code_mark` is how the format of the document marks code in a sentence.
fn parse_document(mut output: ReaderOutput, text: &str, directive_pattern: &Regex, code_mark: CodeMark) -> Parsed {
    output.remove_code_skips_of_prose_lines();
    let source_lines: Vec<&str> = text.split('\n').collect();
    let lines: BTreeMap<LineNumber, LineDecision> =
        prose_or_masked_line_numbers(&output).map(|line_number| (line_number, LineDecision::default())).collect();
    let raw_lines = lines
        .keys()
        .filter_map(|&line_number| {
            let line = source_lines.get(line_number.index())?;
            let text = line.strip_suffix('\r').unwrap_or(line).to_string();
            Some((line_number, RawLine { text, start: ByteInLine::ZERO }))
        })
        .collect();
    let decisions = Decisions {
        lines: &lines,
        segment_tags: &[Tag::None],
        raw_lines: Arc::new(raw_lines),
        code_mark: Some(code_mark),
    };
    let mut prose = units(&output, &decisions);
    prose.sort_units();
    let content_line_numbers = content_line_numbers(&output);
    let directives = directives_of(&output.markup, directive_pattern, |number, _| {
        document_directive_placement(&source_lines, &content_line_numbers, number)
    });
    Parsed { prose, directives, findings: output.findings, skips: output.skips, ..Parsed::default() }
}

fn shape_of(comment: &Comment) -> CommentShape {
    let lines = comment
        .lines
        .iter()
        .map(|line| ShapeLine {
            number: line.number,
            comment_with_syntax: line.start..line.end(),
            uncommented_text: line.source_range_of(&line.uncommented),
            starts_with_ignored_block: line.starts_with_ignored_block,
        })
        .collect();
    CommentShape {
        kind: comment.kind,
        form: comment.form,
        doc_marker: comment.doc_marker.clone(),
        follows_code: comment.follows_code,
        lines,
    }
}

/// Returns the finding `split-doc-comment` for `split`.
/// `source_lines` contains the lines of the file.
/// The column counts characters, as the column of a finding of a reader does.
fn split_finding(split: Split, source_lines: &[&str]) -> Finding {
    let message = match split.cut {
        Cut::Plain => {
            "a plain comment splits the doc comment: move the plain comment out of the doc comment, or delete it"
        }
        Cut::BlankLine => {
            "a blank line splits the doc comment: delete the blank line, or write an empty doc comment line there"
        }
        Cut::Attribute => "an attribute splits the doc comment: move the attribute above or below the doc comment",
    };
    let before = source_lines.get(split.line.index()).and_then(|text| text.get(..split.offset.get()));
    let column = CharColumn::after(CharCount::new(before.map_or(split.offset.get(), |text| text.chars().count())));
    Finding::new(split.line, "split-doc-comment", message, Severity::Error, column)
}

/// Reads each comment of `comments` with its reader.
/// `comments` are the comments of `text`, the source of the file `path` of the kind `kind`.
/// Each returned read contains the indices of the comments that the reader read as one and the output that it produced.
/// The reader of each doc comment is the format or custom reader that `settings.formats` configures for its language.
/// When `Comment::split` records a split before a doc comment, its output also contains a `split-doc-comment` finding.
/// The reader of plain comments reads a plain comment and any comment of a language without a configured format.
/// Each read pairs with the tags that the comment layer applies to it.
/// These are the configured tags of its language's doc format, or the project's top-level tags for a plain comment.
fn read_comments<'a>(
    path: &str,
    kind: FileKind,
    text: &str,
    comments: &[Comment],
    settings: &Settings<'a>,
    tool_directives: &tool_directives::ToolDirectiveMatches,
) -> CommentReads<'a> {
    let (tags_by_language, language) = (settings.tags_by_language, kind.language());
    // The plain tags of a Go file include the notes of `go/doc` too.
    // The reason is that `readNotes` accepts a marker such as `BUG(who):` in any comment.
    let plain_tags = if language == Some(Language::Go) { settings.go_tags } else { settings.tags };
    let formats = settings.formats;
    let source_lines: Vec<&str> = text.lines().collect();
    let example_output_numbers = plain_comments::go::example_output_numbers(path, text, comments);
    let go_file = (language == Some(Language::Go) && comments.iter().any(|comment| comment.kind == CommentKind::Doc))
        .then(|| go_context(text));
    let plain_input = plain_comments::Input {
        source_lines: &source_lines,
        tags: plain_tags,
        example_output_numbers: &example_output_numbers,
        language,
        tools: tool_directives,
        use_directives: settings.use_directives,
    };
    let mut overrides = judge::JudgmentOverrideState::default();
    let mut reads = Vec::new();
    let mut index = 0;
    while index < comments.len() {
        let comment = &comments[index];
        let start_index = index;
        let Some(format) = doc_format(comment, formats) else {
            // The reader of plain comments also reads a doc comment that no doc tool reads here.
            // A format that Tersely does not support yet has no reader of its own.
            index += 1;
            let output = plain_comments::read(comment, &plain_input, &comments[index..], &mut overrides);
            reads.push(CommentRead { comment_indices: vec![start_index], output, tags: plain_tags });
            continue;
        };
        let layer_tags =
            comment.code_kind.map_or(plain_tags, |code_kind| tags_by_language.tags_of_language(code_kind.id));
        let mut output = match format.reader {
            ReaderDispatch::Comment(read) => {
                index += 1;
                let project_tags = settings.doc_tags.project_tags_of(format.key);
                let mut output = read(comment, project_tags);
                // A message can contain a name that the reader read, and a mask can replace that name.
                if !output.findings.is_empty()
                    && let Some(source_comment) = comment.source_comment()
                {
                    output.copy_messages_of(&read(&source_comment, project_tags));
                }
                output
            }
            ReaderDispatch::Docstring(read) => {
                index += 1;
                match formats.python_docstring_style() {
                    Some(style) => read(comment, style, &source_lines, settings.rst_default_role),
                    None => ReaderOutput::default(),
                }
            }
            ReaderDispatch::Go(read) => {
                index = doc_comment_group_end(comments, start_index);
                let group: Vec<&Comment> = comments[start_index..index].iter().collect();
                let empty_ctx = GoContext::default();
                read(&group, go_file.as_ref().unwrap_or(&empty_ctx))
            }
            ReaderDispatch::Help(read) => {
                // A help block and the comment before a parameter are comments on consecutive lines.
                index = doc_comment_group_end(comments, start_index);
                let group: Vec<&Comment> = comments[start_index..index].iter().collect();
                read(&group)
            }
        };
        output.findings.extend(comment.split.map(|split| split_finding(split, &source_lines)));
        reads.push(CommentRead { comment_indices: (start_index..index).collect(), output, tags: layer_tags });
    }
    CommentReads { reads, overridden_judgments: overrides.overridden_judgments }
}

/// Returns the units that the rules read in `text`, the source of the file `path` of the kind `kind`.
/// The units are lines that a person can read.
/// A unit starts with a line of its number, its first place as `line:column`, its scope and its tag.
/// Each sentence of the unit follows on a line of its own, and a unit with no sentences has its text on one line.
/// Masked bytes are `*`, as the rules read them, and a line feed inside a sentence is ` ⏎ `.
/// After the units, each list has a line with the numbers of its lead and of its items.
/// The hidden command `tersely debug prose` prints these lines.
pub(crate) fn debug_prose(path: &str, kind: FileKind, text: &str, settings: &Settings<'_>) -> Vec<String> {
    let Some(parsed) = parse(path, kind, text, settings) else {
        return Vec::new();
    };
    let source: Vec<&str> = text.lines().collect();
    let mut lines = Vec::new();
    for (number, unit) in parsed.prose.units.iter().enumerate() {
        let start = unit.place(ByteOffset::ZERO).map_or_else(
            || "-".to_string(),
            |place| {
                let line = source.get(place.line.index()).copied().unwrap_or_default();
                // The column counts characters, as the column of a finding does.
                let offset = place.offset.get();
                let column = line.get(..offset).map_or(offset, |before| before.chars().count()) + 1;
                format!("{}:{column}", place.line)
            },
        );
        let tag = if unit.tag == Tag::None { String::new() } else { format!(" {:?}", unit.tag) };
        lines.push(format!("#{number} {start} {:?}{tag}", unit.scope));
        let spans: Vec<Span> =
            if unit.sentences.is_empty() { vec![Span::from_bytes(0, unit.text.len())] } else { unit.sentences.clone() };
        for span in spans {
            let sentence = unit.text.get(span.byte_range()).unwrap_or_default().replace('\n', " ⏎ ");
            lines.push(format!("    {sentence}"));
        }
    }
    for list in &parsed.prose.lists {
        let items: Vec<String> = list.item_unit_indices.iter().map(|item| format!("#{item}")).collect();
        let lead = list.lead_unit_index.map_or_else(|| "-".to_string(), |lead| format!("#{lead}"));
        lines.push(format!("list: lead {lead}, items {}", items.join(" ")));
    }
    lines
}

/// Returns a line for each block that the parse layer reads in `text`.
/// `text` is the source of the file `path` of the kind `kind`.
/// The function reads each comment with its reader as `parse` does, and a Markdown or reStructuredText file whole.
/// The line of a block contains the line number of the first place of the block, its scope and its text.
/// The line number is 0 for a block without a place.
/// Masked text is in backticks, the line omits dropped text, and a break is ` | `.
/// After the blocks of a comment, each finding of the parse layer on the comment has a line.
/// That line contains the line number of the finding, its column, its rule and its message.
/// The hidden command `tersely debug blocks` prints these lines, so a person can read what the readers produce.
pub(crate) fn debug_blocks(path: &str, kind: FileKind, text: &str, settings: &Settings<'_>) -> Vec<String> {
    let (block_ignores, token_ignores, tags) = (settings.block_ignores, settings.token_ignores, settings.tags);
    let source_lines: Vec<&str> = text.lines().collect();
    let mut lines = Vec::new();
    if kind.reading == Reading::Markdown {
        let masked_document = ignores::apply_to_document(text, block_ignores, token_ignores);
        let mut output = read_markdown(path, text, &masked_document, settings);
        output.apply_masked_ranges(&masked_document.masked_ranges_by_line, &source_lines);
        append_debug_blocks(&output, &mut lines);
        return lines;
    }
    if kind.reading == Reading::Rst {
        let masked_document = ignores::apply_to_document(text, block_ignores, token_ignores);
        let mut output = rst::read_document_without(
            &masked_document.text,
            &masked_document.blanked_ranges,
            tags,
            settings.rst_default_role,
        );
        output.apply_masked_ranges(&masked_document.masked_ranges_by_line, &source_lines);
        append_debug_blocks(&output, &mut lines);
        return lines;
    }
    let mut comments = comments_with(path, kind, text, &settings.formats.doc_syntax_by_language()).unwrap_or_default();
    if kind.language() == Some(Language::Go) && plain_comments::go::is_generated(text, &comments) {
        return lines;
    }
    let ignored_ranges = ignores::apply_to_comments(&mut comments, block_ignores, token_ignores);
    let tool_directives = tool_directives::read(text, &comments, kind);
    for CommentRead { mut output, .. } in read_comments(path, kind, text, &comments, settings, &tool_directives).reads {
        output.apply_masked_ranges(&ignored_ranges.masked_ranges_by_line, &source_lines);
        append_debug_blocks(&output, &mut lines);
    }
    lines
}

/// This struct is a row of a plain comment with what the judgment of the shape decided for it.
#[derive(Debug, serde::Serialize)]
pub(crate) struct JudgedLine {
    /// This is the number of the first line of the comment.
    /// Two comments can start on one line, so `input` distinguishes the comments, and this number does not.
    pub(crate) comment: usize,
    /// This is the index of the comment among the comments that the reader of plain comments read in the file.
    /// The rows of one comment form one input of the judgment.
    #[serde(skip)]
    pub(crate) input: usize,
    pub(crate) line: usize,
    /// This is the byte offset in the source line where the text that the judgment reads starts.
    pub(crate) start: usize,
    pub(crate) doc: bool,
    /// This is true when the row reached the judgment: no earlier test settled it, and it contains text.
    pub(crate) reached: bool,
    /// This is `table` or `code`, and nothing for a row that the judgment found to be prose or did not reach.
    pub(crate) shape: Option<&'static str>,
    /// This is the stratum of a row that reached the judgment, which the evaluation set of `tests/judge` samples by.
    pub(crate) stratum: Option<String>,
    /// This is the text that the judgment reads.
    pub(crate) text: String,
}

/// Returns each row of each plain comment of a code file, with what the judgment of the shape decided for it.
/// The hidden command `tersely debug judge` prints them, and the tools of `tools/judge` read them.
pub(crate) fn debug_judge(path: &str, kind: FileKind, text: &str, settings: &Settings<'_>) -> Vec<JudgedLine> {
    if kind.is_document() {
        return Vec::new();
    }
    let mut comments = comments_with(path, kind, text, &settings.formats.doc_syntax_by_language()).unwrap_or_default();
    if kind.language() == Some(Language::Go) && plain_comments::go::is_generated(text, &comments) {
        return Vec::new();
    }
    ignores::apply_to_comments(&mut comments, settings.block_ignores, settings.token_ignores);
    let tool_directives = tool_directives::read(text, &comments, kind);
    let mut judged_lines = Vec::new();
    for (input, CommentRead { comment_indices, output, .. }) in
        read_comments(path, kind, text, &comments, settings, &tool_directives).reads.into_iter().enumerate()
    {
        for row in output.judged_rows {
            // The judgment reads the lines of the comments after `block-ignores` and `token-ignores`.
            // So the text originates from those lines, and not from the source.
            let line = comment_indices.iter().flat_map(|&index| &comments[index].lines).find(|line| {
                line.number == row.line_number && (line.start..=line.end()).contains(&row.text_range.start)
            });
            let text = line
                .and_then(|line| line.checked_text_in(&line.comment_range_of(&row.text_range)))
                .unwrap_or_default()
                .to_string();
            let shape = match row.skip {
                Some(Skip::Aligned) => Some("table"),
                Some(Skip::CodeLike) => Some("code"),
                _ => None,
            };
            let stratum = row.reached_judgment.then(|| judge::stratum(&text, row.is_in_aligned_table));
            judged_lines.push(JudgedLine {
                comment: row.comment_first_line.get(),
                input,
                line: row.line_number.get(),
                start: row.text_range.start.get(),
                doc: row.is_doc_comment,
                reached: row.reached_judgment,
                shape,
                stratum,
                text,
            });
        }
    }
    judged_lines
}

/// Returns the end of the run of doc comments that starts at `start`: the comments on adjacent lines.
/// The help comments of PowerShell form such a run, and so do the doc comments of Go.
/// `go/ast` joins such comments into one `CommentGroup`, and the reader of Go reads the group.
fn doc_comment_group_end(comments: &[Comment], start: usize) -> usize {
    let mut end = start + 1;
    while end < comments.len()
        && comments[end].kind == CommentKind::Doc
        && comments[end]
            .lines
            .first()
            .zip(comments[end - 1].lines.last())
            .is_some_and(|(next, prev)| next.number <= prev.number.next())
    {
        end += 1;
    }
    end
}

/// Appends the line of each block of `output` to `lines`, in the form that `debug_blocks` describes.
fn append_debug_blocks(output: &ReaderOutput, lines: &mut Vec<String>) {
    for block in &output.blocks {
        let line =
            block.runs.iter().flat_map(|run| run.places.iter()).flatten().next().map_or(0, |place| place.line.get());
        let mut formatted = String::new();
        for run in &block.runs {
            match run.kind {
                Kind::Prose => formatted.push_str(&run.text),
                Kind::Masked => {
                    formatted.push('`');
                    formatted.push_str(&run.text);
                    formatted.push('`');
                }
                Kind::Dropped => {}
                Kind::Break(_) => formatted.push_str(" | "),
            }
        }
        lines.push(format!("{line}: {:?}: {}", block.scope, formatted.trim()));
    }
    for finding in &output.findings {
        lines.push(format!("{}:{}: {}: {}", finding.line, finding.column, finding.rule_id, finding.message));
    }
}

/// Returns the prose of the Markdown file `text` under the settings of a project that sets nothing, for the tests.
#[cfg(test)]
pub(crate) fn markdown_prose(text: &str) -> ProseMap {
    parse_named("a.md", text, &Settings::defaults()).unwrap_or_default().prose
}

#[cfg(test)]
impl Settings<'static> {
    /// Returns the settings of a project that sets nothing, for the tests.
    /// The defaults live as long as the test process, so the settings can borrow them.
    pub(crate) fn defaults() -> Self {
        Self {
            block_ignores: &[],
            token_ignores: &[],
            tags: Box::leak(Box::new(Tags::new::<&str>(&[], &[]))),
            go_tags: Box::leak(Box::new(Tags::new::<&str>(&[], &[]).for_go())),
            doc_tags: Box::leak(Box::default()),
            // The tests of the readers read each language with its first format.
            formats: Box::leak(Box::new(DocFormatByLanguage::all())),
            tags_by_language: Box::leak(Box::default()),
            rst_default_role: None,
            use_directives: true,
        }
    }
}

#[cfg(test)]
mod tests;
