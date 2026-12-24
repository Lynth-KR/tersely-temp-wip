// SPDX-License-Identifier: MIT
//! This module reads a plain comment: a comment that no reader of a doc comment format accepts.
//!
//! No tool reads such a comment, so Tersely reads it as GFM, the convention that people write in comments.
//! A fence and a prompt mark code before GFM reads the text, and an indent marks no code.
//! This module reads a comment in four steps:
//!
//! 1. It selects the text of each line without the delimiters as a byte range, so each byte retains its source place.
//! 2. It marks each line that certainly contains no prose: code in a fence or after a prompt, or a tool directive.
//!    It asks `judge` about each other line.
//!    A line that `judge` finds to be a label of code, a banner or aligned text contains no prose either.
//!    A line that looks like code contains no prose, and the reader notes it for `code-like-comment`.
//! 3. It groups the other lines into runs.
//!    A run ends at each such line, and at each line that opens with a tag or a directive of another tool and prose.
//!    A tag is a tag of the project, a comment annotation or the marker of a note of `go/doc`.
//!    Each paragraph of a run loses the indent that its lines share, so GFM reads no indent as code.
//! 4. It reads each run as GFM, unless the run nests more than 100 levels.
//!
//! A line of a directive, of a license or of a line tag passes to the comment layer in a run of its own.

use std::collections::BTreeSet;
use std::ops::Range;

use crate::text::position::LineNumber;

use super::extract::{Comment, CommentForm, CommentKind, CommentLineOffset, Line, comment_line_range};
use super::ir::blocks::{JudgedRow, ReaderOutput, Skip};
use super::judge::{
    Judgment, JudgmentOverrideState, Shape, classify_shapes, has_code_after_close, is_banner, is_decoration,
    is_heading_underline, is_tool_or_code_label,
};
use super::language::{BlockCommentKind, Language};
use super::line_opening::{Opening, Tags, opening};
use super::markdown::{Source, gfm};
use super::nesting;
use super::tool_directives::{self, LineToolDirectives, ToolDirectiveMatches};

pub(crate) mod go;

/// Returns the byte length of the blanks at the start of `text`.
fn leading_whitespace_len(text: &str) -> usize {
    text.len() - text.trim_start().len()
}

/// This struct is a line of a plain comment after `stripped_lines_of` removes its delimiters.
/// `dedent_run` removes the indent that the lines of a paragraph still share.
struct StrippedLine {
    number: LineNumber,
    /// This is the byte range of the stripped text in `text_with_syntax`.
    text_range: Range<CommentLineOffset>,
}

fn trimmed_range(line: &Line, range: Range<CommentLineOffset>) -> Range<CommentLineOffset> {
    let inner = line.text_in(&range);
    let start = range.start + leading_whitespace_len(inner);
    start..start.max(range.start + inner.trim_end().len())
}

/// Returns the stripped lines of `comment`, each with the range of its text without the comment syntax.
/// Extraction removes that syntax, except the `=begin` and `=end` lines of Ruby, which this function empties.
/// Additional marker characters, as in `//// text`, remain part of the text.
fn stripped_lines_of(comment: &Comment) -> Vec<StrippedLine> {
    let build_line = |index: usize, text_range: Range<CommentLineOffset>| {
        let line = &comment.lines[index];
        StrippedLine { number: line.number, text_range }
    };
    match comment.form {
        CommentForm::Line(_) => comment
            .lines
            .iter()
            .enumerate()
            .map(|(index, line)| {
                let range = &line.uncommented;
                // One blank after the comment marker separates it from the text.
                // The rest of the indent stays for the judgment of aligned text.
                let mut text_start = range.start + usize::from(line.text_from(range.start).starts_with(' '));
                // A comment after code contains one line, so the blanks before its text form no indent.
                if comment.follows_code && index == 0 {
                    text_start += leading_whitespace_len(line.text_from(text_start));
                }
                build_line(index, text_start..range.end.max(text_start))
            })
            .collect(),
        CommentForm::Block(BlockCommentKind::C) => c_block_lines(comment),
        CommentForm::Block(BlockCommentKind::RubyEmbdoc) => {
            let last_index = comment.lines.len() - 1;
            comment
                .lines
                .iter()
                .enumerate()
                .map(|(index, line)| {
                    let text = &line.text_with_syntax;
                    let is_delimiter_line = index == 0 || index == last_index && text.starts_with("=end");
                    let text_end = if is_delimiter_line { 0 } else { text.trim_end().len() };
                    build_line(index, comment_line_range(0..text_end))
                })
                .collect()
        }
        CommentForm::Block(_) | CommentForm::Docstring(_) => comment
            .lines
            .iter()
            .enumerate()
            .map(|(index, line)| build_line(index, trimmed_range(line, line.uncommented.clone())))
            .collect(),
    }
}

/// Returns the stripped lines of a C-style block comment, starting from the uncommented range of each line.
/// The first line loses its blanks.
/// A margin is the blanks and the `*` that the extraction removes from a later line.
/// A later line with a margin also loses one blank after the margin.
/// A later line without a margin loses the indent that all such lines share, which aligns them with the text after the
/// opener `/*`.
/// Then the later lines lose the indent that they all share.
fn c_block_lines(comment: &Comment) -> Vec<StrippedLine> {
    let mut ranges: Vec<_> = comment.lines.iter().map(|line| line.uncommented.clone()).collect();
    let line_text_of = |index: usize, range: &Range<CommentLineOffset>| comment.lines[index].text_in(range);
    let has_margin = |index: usize, range: &Range<CommentLineOffset>| {
        index > 0 && comment.lines[index].text_in(&(CommentLineOffset::ZERO..range.start)).trim_start() == "*"
    };
    ranges[0] = trimmed_range(&comment.lines[0], ranges[0].clone());
    let indent_without_margin = (1..ranges.len())
        .filter(|&index| !has_margin(index, &ranges[index]) && !line_text_of(index, &ranges[index]).trim().is_empty())
        .map(|index| leading_whitespace_len(line_text_of(index, &ranges[index])))
        .min()
        .unwrap_or(0);
    for (index, range) in ranges.iter_mut().enumerate().skip(1) {
        let line_text = line_text_of(index, range);
        let indent_len = if has_margin(index, range) {
            line_text.chars().next().filter(|ch| ch.is_whitespace()).map_or(0, char::len_utf8)
        } else {
            // A blank line can be shorter than the indent, and a blank outside ASCII has several bytes.
            line_text.floor_char_boundary(indent_without_margin)
        };
        range.start += indent_len;
    }
    let shared_indent = (1..ranges.len())
        .map(|index| line_text_of(index, &ranges[index]))
        .filter(|line| !line.trim().is_empty())
        .map(leading_whitespace_len)
        .min()
        .unwrap_or(0);
    for (index, range) in ranges.iter_mut().enumerate().skip(1) {
        let line_text = line_text_of(index, range);
        let start = range.start + line_text.floor_char_boundary(shared_indent);
        *range = start..start.max(range.start + line_text.trim_end().len());
    }
    ranges
        .into_iter()
        .enumerate()
        .map(|(index, text_range)| {
            let line = &comment.lines[index];
            StrippedLine { number: line.number, text_range }
        })
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LineClassification {
    /// The line contains prose, and the field is true when a tag or a directive of another tool opens it.
    Prose { has_opening_tag: bool },
    /// The line passes to the comment layer alone: a directive, a license line or a line tag.
    CommentLayer,
    /// The line contains no prose, and the field is the reason that rules read, when the line has one.
    Skipped(Option<Skip>),
}

/// This struct records whether open `tersely-not` directives disable shape judgments at a line.
#[derive(Clone, Copy)]
struct ShapeOverrideState {
    disables_aligned: bool,
    disables_code: bool,
}

/// This struct stores the per-line facts collected before batch shape classification.
struct PreliminaryLine<'a> {
    text: &'a str,
    opening: Opening,
    early_classification: Option<LineClassification>,
    shape_overrides: ShapeOverrideState,
}

struct ShapeDecision {
    judgment: Judgment,
    skip: Skip,
    is_disabled: bool,
}

/// This struct contains the data of the whole file that the reader of plain comments needs.
pub(crate) struct Input<'a> {
    pub(crate) source_lines: &'a [&'a str],
    /// These are the tags of the project, which end a run of lines.
    pub(crate) tags: &'a Tags,
    /// This contains the line numbers of test output comments, such as those that `go::example_output_numbers` returns.
    /// Such a line is code.
    pub(crate) example_output_numbers: &'a BTreeSet<LineNumber>,
    pub(crate) language: Option<Language>,
    pub(crate) tools: &'a ToolDirectiveMatches,
    /// This is `Settings::use_directives` of the parse layer.
    pub(crate) use_directives: bool,
}

/// Runs the first pass over `lines` in source order, and updates `overrides`.
/// The pass classifies each line whose classification is certain or follows from that line alone.
fn classify_preliminary_lines<'a>(
    comment: &'a Comment,
    lines: &[StrippedLine],
    input: &Input<'_>,
    following: &[Comment],
    overrides: &mut JudgmentOverrideState,
) -> Vec<PreliminaryLine<'a>> {
    let Input { source_lines, tags, example_output_numbers, language, tools, use_directives } = *input;
    let has_trailing_code = has_code_after_close(comment, source_lines, following);
    let mut is_in_fence = false;
    // A directive of Tersely changes `overrides` for the lines after it, so each line records that state.
    let mut preliminary_lines = Vec::with_capacity(lines.len());
    for (index, line) in lines.iter().enumerate() {
        let text = comment.lines[index].text_in(&line.text_range);
        let follows_code = comment.follows_code && index == 0;
        let follows_text = preliminary_lines.last().is_some_and(|previous: &PreliminaryLine<'_>| {
            previous.early_classification.is_none() && !previous.text.trim().is_empty()
        });
        let is_fence = text.trim_start().starts_with("```") || text.trim_start().starts_with("~~~");
        let is_prompt = text.trim_start().starts_with(">>>") || text.trim_start().starts_with("$ ");
        let is_code_line = example_output_numbers.contains(&line.number) || is_fence || is_in_fence || is_prompt;
        is_in_fence ^= is_fence;
        let line_directives = tool_directives::line_directives_of(
            tools,
            line.number,
            comment.lines[index].source_offset_of(line.text_range.start),
            text,
        );
        let skips_tool_directive = line_directives == LineToolDirectives::SkipLine;
        let tool_ranges = match line_directives {
            LineToolDirectives::SkipLine => Vec::new(),
            LineToolDirectives::MaskRanges(ranges) => ranges,
        };
        let opening_kind = opening(text, tags, tags.reads_note_at(comment, index), tool_ranges).kind;
        let is_label =
            has_trailing_code || follows_code && is_tool_or_code_label(comment, source_lines, text, language);
        // An example in a fence contains no directive, so the test for code is first.
        // The tests for a directive and a license line precede the tests of the look.
        // So a directive works whatever its look.
        // A tag counts only on a line that can contain prose, so its test follows the tests of the look.
        let early_classification = if is_code_line {
            Some(LineClassification::Skipped(Some(Skip::Code)))
        } else if matches!(opening_kind, Opening::Directive(_) | Opening::NoProse) {
            if use_directives && let Opening::Directive(at) = opening_kind {
                overrides.apply_directive(&text[at..]);
            }
            Some(LineClassification::CommentLayer)
        } else if skips_tool_directive {
            // A directive of another tool is certainly not prose.
            Some(LineClassification::Skipped(None))
        } else if is_label && !overrides.is_disabled(Judgment::Label) {
            Some(LineClassification::Skipped(None))
        } else {
            if is_label {
                overrides.record_override(Judgment::Label, line.number);
            }
            if is_banner(text) {
                if overrides.is_disabled(Judgment::Banner) {
                    overrides.record_override(Judgment::Banner, line.number);
                    None
                } else {
                    Some(LineClassification::Skipped(Some(Skip::Banner)))
                }
            } else if follows_text && is_heading_underline(text) {
                // The reader of Markdown reads the line, so the judgment of the shape must not read it as code.
                Some(LineClassification::Prose { has_opening_tag: false })
            } else if is_decoration(text) {
                Some(LineClassification::Skipped(Some(Skip::Decoration)))
            } else {
                None
            }
        };
        let shape_overrides = ShapeOverrideState {
            disables_aligned: overrides.is_disabled(Judgment::Aligned),
            disables_code: overrides.is_disabled(Judgment::Code),
        };
        preliminary_lines.push(PreliminaryLine { text, opening: opening_kind, early_classification, shape_overrides });
    }
    preliminary_lines
}

/// Returns the blocks of the plain comment `comment` of the file that `input` describes.
/// `following` contains the comments after `comment`.
/// `overrides` contains the `tersely-not` directives that are open.
/// A run that nests more than 100 levels of lists or block quotes produces no block and a finding.
/// The other runs still produce their blocks, because a directive is a run of its own.
pub(crate) fn read(
    comment: &Comment,
    input: &Input<'_>,
    following: &[Comment],
    overrides: &mut JudgmentOverrideState,
) -> ReaderOutput {
    let lines = stripped_lines_of(comment);
    let preliminary_lines = classify_preliminary_lines(comment, &lines, input, following, overrides);
    let mut output = ReaderOutput::default();
    let mut runs: Vec<GfmRun> = Vec::new();
    let mut current_run = GfmRun::default();
    // The judgment of the shape reads the lines that no test above classified.
    // A classified line or a blank line ends a run.
    let texts_for_judgment: Vec<Option<&str>> = preliminary_lines
        .iter()
        .map(|line| (line.early_classification.is_none() && !line.text.trim().is_empty()).then_some(line.text))
        .collect();
    let is_doc_comment = comment.kind == CommentKind::Doc;
    let classified_shapes = classify_shapes(&texts_for_judgment, is_doc_comment);
    for (index, (line, preliminary)) in lines.iter().zip(preliminary_lines).enumerate() {
        let shape_decision = match classified_shapes[index] {
            Some(Shape::AlignedTable | Shape::MarkdownTable) => Some(ShapeDecision {
                judgment: Judgment::Aligned,
                skip: Skip::Aligned,
                is_disabled: preliminary.shape_overrides.disables_aligned,
            }),
            Some(Shape::Code) => Some(ShapeDecision {
                judgment: Judgment::Code,
                skip: Skip::CodeLike,
                is_disabled: preliminary.shape_overrides.disables_code,
            }),
            None => None,
        };
        output.judged_rows.push(JudgedRow {
            comment_first_line: comment.lines[0].number,
            line_number: line.number,
            text_range: comment.lines[index].source_range_of(&line.text_range),
            is_doc_comment,
            reached_judgment: texts_for_judgment[index].is_some(),
            is_in_aligned_table: classified_shapes[index] == Some(Shape::AlignedTable),
            skip: shape_decision.as_ref().map(|decision| decision.skip),
        });
        let classification = if let Some(early) = preliminary.early_classification {
            early
        } else if let Some(ShapeDecision { skip, is_disabled: false, .. }) = shape_decision {
            LineClassification::Skipped(Some(skip))
        } else {
            if let Some(ShapeDecision { judgment, is_disabled: true, .. }) = shape_decision {
                overrides.record_override(judgment, line.number);
            }
            if preliminary.opening == Opening::LineTag {
                LineClassification::CommentLayer
            } else {
                LineClassification::Prose { has_opening_tag: matches!(preliminary.opening, Opening::ProseAfter(_)) }
            }
        };
        match classification {
            LineClassification::Skipped(skip) => {
                if let Some(skip) = skip {
                    output.skips.insert(line.number, skip);
                }
                runs.push(std::mem::take(&mut current_run));
            }
            LineClassification::CommentLayer => {
                runs.push(std::mem::take(&mut current_run));
                runs.push(GfmRun {
                    starts_with_tag: false,
                    lines: vec![RunLine { line_index: index, text_range: line.text_range.clone() }],
                });
            }
            LineClassification::Prose { has_opening_tag } => {
                if has_opening_tag && !preliminary.text.trim().is_empty() {
                    runs.push(std::mem::replace(&mut current_run, GfmRun { starts_with_tag: true, lines: Vec::new() }));
                }
                current_run.lines.push(RunLine { line_index: index, text_range: line.text_range.clone() });
            }
        }
    }
    runs.push(current_run);
    for run in runs {
        let source = markdown_source_of(comment, &dedent_run(comment, run));
        match gfm::blocks(&source) {
            Ok(run_output) => output.append(run_output),
            Err(overflow) => {
                output.findings.push(nesting::comment_finding(&comment.lines, overflow, "block quotes or lists"));
            }
        }
    }
    output
}

/// This struct pairs the index of a line in the comment with the byte range of that line inside `text_with_syntax`.
struct RunLine {
    line_index: usize,
    text_range: Range<CommentLineOffset>,
}

/// This struct is a run of lines that the reader reads as one text of GFM.
#[derive(Default)]
struct GfmRun {
    /// This is true when a tag or a directive of another tool opens the first line, with prose after it.
    starts_with_tag: bool,
    lines: Vec<RunLine>,
}

/// Returns the lines of `run` without the indent that the lines of each paragraph share.
/// GFM reads an indent of four columns as code, and an indent marks no code in a plain comment.
/// The first line of a run that a tag or a directive of another tool opens retains its text.
/// The comment layer cuts that tag or directive by its offset.
/// The text after that tag or directive starts at another column, so the indent of that text does not count.
fn dedent_run(comment: &Comment, run: GfmRun) -> Vec<RunLine> {
    let mut lines = run.lines;
    let line_text_of = |line: &RunLine| comment.lines[line.line_index].text_in(&line.text_range);
    let mut paragraph_start = 0;
    while paragraph_start < lines.len() {
        let paragraph_end = (paragraph_start..lines.len())
            .find(|&at| line_text_of(&lines[at]).trim().is_empty())
            .unwrap_or(lines.len());
        let retained_count = usize::from(run.starts_with_tag && paragraph_start == 0);
        let shared_indent = lines[paragraph_start..paragraph_end]
            .iter()
            .skip(retained_count)
            .map(|line| leading_whitespace_len(line_text_of(line)))
            .min()
            .unwrap_or(0);
        for line in lines[paragraph_start..paragraph_end].iter_mut().skip(retained_count) {
            let text = line_text_of(line);
            line.text_range.start += text.floor_char_boundary(shared_indent);
        }
        paragraph_start = paragraph_end + 1;
    }
    lines
}

/// Returns the text of the lines of `run` with a line feed between two lines, and the source place of each byte.
fn markdown_source_of(comment: &Comment, run: &[RunLine]) -> Source {
    let mut source = Source::default();
    for (run_index, run_line) in run.iter().enumerate() {
        if run_index > 0 {
            source.text.push('\n');
            source.places.push(None);
        }
        let line = &comment.lines[run_line.line_index];
        source.places.extend(line.places_in(&run_line.text_range));
        source.text.push_str(line.text_in(&run_line.text_range));
    }
    source
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::comment_layer::decide;
    use crate::parse::comments_of;
    use crate::parse::extract::CommentKind;
    use crate::parse::ir::map::{Place, ProseMap, Scope, Tag};
    use crate::parse::ir::units::units;
    use std::collections::BTreeMap;

    /// Reads each plain comment of the source `text` of the file `path`, and returns the units and the skipped lines.
    fn read_all(path: &str, text: &str, tags: &Tags) -> (ProseMap, BTreeMap<usize, Skip>) {
        let lines: Vec<&str> = text.lines().collect();
        let mut view = ProseMap::default();
        let mut skip_by_line = BTreeMap::new();
        let comments = comments_of(path, text).unwrap_or_default();
        let example_output_numbers = go::example_output_numbers(path, text, &comments);
        let tools = tool_directives::read_named(path, text, &comments);
        let mut overrides = JudgmentOverrideState::default();
        for (index, comment) in comments.iter().enumerate() {
            if comment.kind != CommentKind::Plain {
                continue;
            }
            let input = Input {
                source_lines: &lines,
                tags,
                example_output_numbers: &example_output_numbers,
                language: crate::parse::FileKind::from_name(path).and_then(crate::parse::FileKind::language),
                tools: &tools,
                use_directives: true,
            };
            let output = read(comment, &input, &comments[index + 1..], &mut overrides);
            let layer = decide(&[comment], &output, tags, &tools);
            view.units.extend(units(&output, &layer.decisions(None)).units);
            skip_by_line.extend(output.skips.into_iter().map(|(line, skip)| (line.get(), skip)));
        }
        (view, skip_by_line)
    }

    /// Reads the comment `comment` alone, of the source whose lines are `lines`, with no tags and no tools.
    fn read_one(comment: &Comment, lines: &[&str]) -> ReaderOutput {
        let (tags, example_output_numbers, tools) = (no_tags(), BTreeSet::new(), ToolDirectiveMatches::new());
        let input = Input {
            source_lines: lines,
            tags: &tags,
            example_output_numbers: &example_output_numbers,
            language: None,
            tools: &tools,
            use_directives: true,
        };
        read(comment, &input, &[], &mut JudgmentOverrideState::default())
    }

    fn texts(view: &ProseMap) -> Vec<&str> {
        view.units.iter().map(|unit| unit.text.as_str()).collect()
    }

    fn no_tags() -> Tags {
        Tags::new::<&str>(&[], &[])
    }

    #[test]
    fn a_fence_and_a_prompt_hold_code() {
        let text = "// Run it:\n// ```\n// make all\n// ```\n// $ make test\n// >>> f()\n// Done.\nfn f() {}\n";
        let (view, skip_by_line) = read_all("a.rs", text, &no_tags());
        assert_eq!(texts(&view), ["Run it:", "Done."]);
        assert_eq!(skip_by_line.keys().copied().collect::<Vec<_>>(), [2, 3, 4, 5, 6]);
        assert!(skip_by_line.values().all(|&skip| skip == Skip::Code));
    }

    #[test]
    fn the_output_of_a_go_example_is_code() {
        let text = "func ExampleF() {\n\t// Prints one.\n\tf()\n\t// Output:\n\t// one\n}\n";
        let (view, skip_by_line) = read_all("a_test.go", text, &no_tags());
        assert_eq!(texts(&view), ["Prints one."]);
        assert_eq!(skip_by_line.into_iter().collect::<Vec<_>>(), [(4, Skip::Code), (5, Skip::Code)]);
    }

    #[test]
    fn a_line_with_only_a_short_run_of_a_marker_character_is_decoration() {
        // CSS has no doc format, and `##` opens no doc comment of Python, so the rest of a doc marker is text.
        let blocks = ["/**\n * Says it.\n */\n", "/*!\n * Says it.\n */\n", "/****\n * Says it.\n */\n"];
        let sources = blocks.map(|text| ("a.css", text)).into_iter().chain([("a.py", "##\n# Says it.\n")]);
        for (path, text) in sources {
            let (view, skip_by_line) = read_all(path, text, &no_tags());
            assert_eq!(texts(&view), ["Says it."], "{text}");
            assert_eq!(skip_by_line.into_iter().collect::<Vec<_>>(), [(1, Skip::Decoration)], "{text}");
        }
        let (_, skip_by_line) = read_all("a.c", "// if (is_open) {\n//   close();\n// }\n", &no_tags());
        assert_eq!(skip_by_line.into_values().collect::<Vec<_>>(), [Skip::CodeLike; 3]);
    }

    #[test]
    fn a_run_that_underlines_a_heading_is_not_decoration() {
        for (text, scopes, skips) in [
            ("# The first title\n# ---\n# Says it.\n", vec![Scope::Heading(2), Scope::Paragraph], vec![]),
            ("# The first title\n# ===\n# Says it.\n", vec![Scope::Heading(1), Scope::Paragraph], vec![]),
            ("# ---\n# Says it.\n", vec![Scope::Paragraph], vec![1]),
            ("# Says it.\n#\n# ---\n", vec![Scope::Paragraph], vec![3]),
            ("# Says it.\n# --\n", vec![Scope::Paragraph], vec![2]),
        ] {
            let (view, skip_by_line) = read_all("a.py", text, &no_tags());
            assert_eq!(view.units.iter().map(|unit| unit.scope).collect::<Vec<_>>(), scopes, "{text}");
            assert_eq!(skip_by_line.into_keys().collect::<Vec<_>>(), skips, "{text}");
        }
    }

    #[test]
    fn a_banner_and_a_table_hold_no_prose() {
        let text = "// =====\n// Says it.\n//   key   value\n//   name  thing\n//////////\nfn f() {}\n";
        let (view, skip_by_line) = read_all("a.rs", text, &no_tags());
        assert_eq!(texts(&view), ["Says it."]);
        let skips = [(1, Skip::Banner), (3, Skip::Aligned), (4, Skip::Aligned), (5, Skip::Banner)];
        assert_eq!(skip_by_line.into_iter().collect::<Vec<_>>(), skips);
    }

    #[test]
    fn a_not_directive_turns_off_the_judgments_that_it_names_up_to_on() {
        let text = concat!(
            "// tersely-not[aligned]: the columns hold sentences.\n",
            "// first    The first sentence of the row.\n",
            "// second   The second sentence of the row.\n",
            "// =====\n",
            "// tersely-on\n",
            "//   key   value\n",
            "//   name  thing\n",
            "fn f() {}\n",
        );
        let (view, skip_by_line) = read_all("a.rs", text, &no_tags());
        assert_eq!(texts(&view), ["first    The first sentence of the row.\nsecond   The second sentence of the row."]);
        let skips = [(4, Skip::Banner), (6, Skip::Aligned), (7, Skip::Aligned)];
        assert_eq!(skip_by_line.into_iter().collect::<Vec<_>>(), skips);
    }

    #[test]
    fn a_not_directive_without_a_list_turns_off_every_judgment() {
        let text =
            "// tersely-not: this block draws its own lines.\n// =====\n//   key   value\n// tersely-on\nfn f() {}\n";
        let (view, skip_by_line) = read_all("a.rs", text, &no_tags());
        assert_eq!(texts(&view), ["=====\nkey   value"]);
        assert_eq!(skip_by_line.into_iter().collect::<Vec<_>>(), []);
    }

    #[test]
    fn an_item_keeps_its_indented_lines() {
        let text = "// Steps:\n// - first\n//   goes on.\nfn f() {}\n";
        let (view, skip_by_line) = read_all("a.rs", text, &no_tags());
        assert_eq!(texts(&view), ["Steps:", "first\ngoes on."]);
        assert_eq!(view.units[1].scope, Scope::ListItem);
        assert!(skip_by_line.is_empty());
    }

    #[test]
    fn a_label_after_closing_code_and_a_marker_of_a_tool_hold_no_prose() {
        let text = "namespace a {\n}  // namespace a\nint x;  // Counts the calls.\n// clang-format on\n";
        let (view, skip_by_line) = read_all("a.cpp", text, &no_tags());
        assert_eq!(texts(&view), ["Counts the calls."]);
        assert!(skip_by_line.is_empty());
    }

    #[test]
    fn only_a_one_line_block_comment_with_code_after_it_is_skipped() {
        let source = concat!(
            "f(/*verbose=*/true);\n",
            "/*label=*/ \"Upload\",\n",
            "/*@__PURE__*/ f();\n",
            "/* Explains it.\n * More. */ f();\n",
            "/* Starts here.\n */ // TODO: describe failure modes\n",
            "/* Also read this. */ /* And this. */ // Read this too.\n",
        );
        let (view, _) = read_all("a.c", source, &no_tags());
        assert_eq!(
            texts(&view),
            [
                "Explains it.\nMore.",
                "Starts here.",
                "describe failure modes",
                "Also read this.",
                "And this.",
                "Read this too."
            ]
        );
    }

    #[test]
    fn a_label_after_a_closing_brace_holds_no_prose_and_a_sentence_there_stays_prose() {
        let source = concat!(
            "namespace outer::inner {\n}; /* END OF Namespace outer::inner. */\n",
            "}  // while\n",
            "}  // end class ULAW\n",
            "} // else leave 'source' as the empty image\n",
            "#endif // This prose is skipped.\n",
            "#else // This prose is skipped too.\n",
            "x = 0123456789abcdef0123456789abcdef01234567 // v1.2\n",
        );
        let (view, skip_by_line) = read_all("a.cpp", source, &no_tags());
        // A label names the construct that the brace ends, so it is neither prose nor code.
        let unit_texts = texts(&view);
        assert_eq!(unit_texts, ["else leave 'source' as the empty image"]);
        assert!(skip_by_line.values().all(|skip| *skip != Skip::CodeLike), "{skip_by_line:?}");
        let (view, _) = read_all(
            "a.js",
            "} // namespace a\n} // end if\n} // Widget::run()\n} // extern \"C\"\n} // Fixes the leak.\n",
            &no_tags(),
        );
        assert_eq!(texts(&view), ["Fixes the leak."]);
    }

    #[test]
    fn a_label_of_a_construct_after_a_closing_brace_contains_no_prose() {
        for (path, source) in [
            ("a.rs", "} // mod app\n} // end mod app\n"),
            ("a.swift", "} // extension String\n"),
            ("a.kt", "} // object Widget\n"),
            ("a.java", "} // record Row\n} // package app\n"),
        ] {
            let (view, _) = read_all(path, source, &no_tags());
            assert_eq!(texts(&view), [""; 0], "{path}");
        }
        let (view, _) = read_all("a.rs", "} // Object is freed by the caller.\n", &no_tags());
        assert_eq!(texts(&view), ["Object is freed by the caller."]);
    }

    #[test]
    fn colon_pairs_and_region_prose_stay_in_plain_comments() {
        let (view, _) = read_all(
            "a.c",
            "/* This describes a\n * dyn:max function.</li>\n * region for the specified band.\n */\nint x;",
            &no_tags(),
        );
        assert_eq!(texts(&view), ["This describes a\ndyn:max function.\nregion for the specified band."]);
        let (view, _) =
            read_all("a.go", "package p\n\n// key:value expressions are handled in composite literals\n", &no_tags());
        assert_eq!(texts(&view), ["key:value expressions are handled in composite literals"]);
    }

    #[test]
    fn tool_directives_require_their_comment_syntax_and_language() {
        let (view, _) = read_all(
            "a.go",
            "//go:build linux\n\npackage p\n\n// go:generate is an example.\n//go:generate stringer\n",
            &no_tags(),
        );
        assert_eq!(texts(&view), ["go:generate is an example."]);
        let (view, _) = read_all("a.cpp", "//go:generate stringer\n// region for the specified band.\n", &no_tags());
        assert_eq!(texts(&view), ["go:generate stringer\nregion for the specified band."]);
        let (view, _) = read_all("a.py", "x = 1 # type: ignoreable\ny = 2 # type: ignore\n", &no_tags());
        assert_eq!(texts(&view), ["type: ignoreable"]);
    }

    #[test]
    fn a_plain_block_comment_keeps_the_stars_after_its_opener_and_before_its_closer_as_text() {
        // CSS has no doc format, so `/**` is the comment opener `/*` and a `*`, which opens an item of a list.
        let (view, _) = read_all("a.css", "/** Says it. **/\na { }\n", &no_tags());
        assert_eq!(texts(&view), ["Says it. *"]);
    }

    #[test]
    fn a_directive_that_looks_like_code_stays_a_directive() {
        let text = "// tersely-ignore[code-like-comment]: keeps f();.\nfn f() {}\n";
        let lines: Vec<&str> = text.lines().collect();
        let comments = comments_of("a.rs", text).unwrap_or_default();
        let output = read_one(&comments[0], &lines);
        assert!(output.skips.is_empty());
        let layer = decide(&[&comments[0]], &output, &no_tags(), &ToolDirectiveMatches::new());
        assert_eq!(layer.directives.len(), 1);
    }

    #[test]
    fn the_star_of_the_opener_closes_nothing() {
        let text = "/*/// Title\nSays it.\n*/\nint x;\n";
        let (view, skip_by_line) = read_all("a.c", text, &no_tags());
        assert_eq!(texts(&view), ["/// Title\nSays it."]);
        assert!(skip_by_line.is_empty());
    }

    #[test]
    fn a_block_comment_loses_its_stars_and_its_shared_indent() {
        let text = "/* Opens it.\n *   Goes on\n *   here. */\nint x;\n";
        let (view, _) = read_all("a.c", text, &no_tags());
        assert_eq!(texts(&view), ["Opens it.\nGoes on\nhere."]);
        assert_eq!(view.units[0].places()[10], Some(Place::on(2, 5)));
    }

    #[test]
    fn a_line_of_a_block_comment_that_is_shorter_than_the_indent_loses_only_its_own_blanks() {
        for blank_line in ["", "  "] {
            let text = format!("/*\n    Opens it.\n{blank_line}\n    Goes on here.\n*/\nint x;\n");
            let (view, _) = read_all("a.c", &text, &no_tags());
            assert_eq!(texts(&view), ["Opens it.", "Goes on here."]);
        }
    }

    #[test]
    fn a_tag_opens_a_run_and_a_directive_goes_to_the_layer() {
        let tags = Tags::new(&["Guide:"], &["Safety:"]);
        let text = "# Does it.\n# Safety: the file\n#   stays open.\n# Guide: a/b.md\n# tersely-off\n# End.\nx = 1\n";
        let (view, _) = read_all("a.py", text, &tags);
        let tagged_units: Vec<_> = view.units.iter().map(|unit| (unit.text.as_str(), unit.tag)).collect();
        assert_eq!(
            tagged_units,
            [("Does it.", Tag::None), ("the file\nstays open.", Tag::AtStart), ("End.", Tag::None)]
        );
    }

    #[test]
    fn a_markdown_table_is_aligned_text_at_any_padding() {
        for table in [
            "// | Name | Use |\n// |---|---|\n// | `run` | It should run the job |\n",
            "// | Name  | Use                   |\n// |-------|-----------------------|\n// | `run` | It should run the job |\n",
            "// Name | Use\n// :--- | ---:\n// `run` | It should run the job\n",
            "// Name | Use\n// --- | ---\n// `run` | It should run the job\n",
        ] {
            let text = format!("// The table lists the names:\n//\n{table}//\n// The rows end here.\nint a;\n");
            let (view, skip_by_line) = read_all("a.c", &text, &no_tags());
            assert_eq!(view.units.len(), 2, "{table}");
            assert_eq!(
                skip_by_line,
                BTreeMap::from([(3, Skip::Aligned), (4, Skip::Aligned), (5, Skip::Aligned)]),
                "{table}"
            );
        }
    }

    #[test]
    fn a_box_of_a_diagram_is_not_a_markdown_table() {
        let (_, skip_by_line) = read_all("a.c", "// |         |\n// |---------|\n// | part[2] |\nint a;\n", &no_tags());
        assert!(skip_by_line.values().all(|skip| *skip != Skip::Aligned), "{skip_by_line:?}");
    }
}
