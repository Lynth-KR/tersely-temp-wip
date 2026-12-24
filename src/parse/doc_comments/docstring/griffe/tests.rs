// SPDX-License-Identifier: MIT
use std::fmt::Write as _;

use super::*;
use crate::parse::comments_with_named;
use crate::parse::extract::CommentKind;

/// Returns the texts that the parser of `style` produces for a docstring.
/// The harness sorts them as it sorts the texts of Griffe.
fn texts(comment: &Comment, style: Style) -> Vec<String> {
    let lines = super::super::griffe_lines(comment);
    let mut collector = MarkdownCollector::default();
    match style {
        Style::MkdocstringsNumpy => numpy(&lines, &mut collector),
        Style::MkdocstringsSphinx => sphinx(&lines, &mut collector),
        Style::Google | Style::Numpy | Style::Sphinx | Style::MkdocstringsGoogle => google(&lines, &mut collector),
    }
    let mut collected_texts: Vec<String> = collector
        .texts
        .iter()
        .map(|text| text.iter().map(|line| line.text.as_str()).collect::<Vec<_>>().join("\n"))
        .filter(|text| !text.is_empty())
        .collect();
    collected_texts.sort();
    collected_texts
}

/// Writes the texts of each docstring of each file of a list, to compare them with those of Griffe 2.4.1.
/// `TERSELY_DUMP_FILES` names a file with `path<TAB>style` on each line, and `TERSELY_DUMP_OUT` the file to write.
#[test]
#[ignore = "a harness that compares the texts of many files with Griffe"]
fn dump_texts() -> Result<(), Box<dyn std::error::Error>> {
    let list = std::fs::read_to_string(std::env::var("TERSELY_DUMP_FILES")?)?;
    let mut report = String::new();
    for row in list.lines() {
        let Some((path, style)) = row.split_once('\t') else { continue };
        let style = match style {
            "numpy" => Style::MkdocstringsNumpy,
            "sphinx" => Style::MkdocstringsSphinx,
            _ => Style::MkdocstringsGoogle,
        };
        let text = std::fs::read_to_string(path)?;
        for comment in comments_with_named(path, &text, Some(style)).unwrap_or_default() {
            if comment.kind == CommentKind::Doc && comment.form.is_docstring() {
                let line = serde_json::json!({"file": path, "line": comment.lines[0].number.get(), "texts": texts(&comment, style)});
                writeln!(report, "{line}")?;
            }
        }
    }
    std::fs::write(std::env::var("TERSELY_DUMP_OUT")?, report)?;
    Ok(())
}

/// Returns the texts that the parser of `style` produces for the module docstring `doc`.
fn texts_of(doc: &str, style: Style) -> Vec<String> {
    let source = format!("\"\"\"{doc}\"\"\"\n");
    let comments = comments_with_named("a.py", &source, Some(style)).unwrap_or_default();
    let mut collected_texts: Vec<String> = comments.first().map(|comment| texts(comment, style)).unwrap_or_default();
    collected_texts.dedup();
    collected_texts
}

// The expected texts are those that Griffe 2.4.1 produces for the same docstring (`Docstring.parse`).

#[test]
fn google_sections_and_admonitions_produce_their_descriptions() {
    let doc = "Summary.\n\nArgs:\n    x (int): The x.\n        More of x.\n    y: The y.\n\nReturns:\n    int: The sum.\n\nNote: A title\n    An admonition.\n\nExamples:\n    Some text.\n\n    >>> f(1)\n    2\n\n    After.\n";
    assert_eq!(
        texts_of(doc, Style::MkdocstringsGoogle),
        ["A title", "After.", "An admonition.", "Some text.", "Summary.", "The sum.", "The x.\nMore of x.", "The y."]
    );
}

#[test]
fn a_google_header_with_no_blank_line_above_is_text() {
    assert_eq!(
        texts_of("Summary.\nArgs:\n    x: Not a section.\n", Style::MkdocstringsGoogle),
        ["Summary.\nArgs:\n    x: Not a section."]
    );
}

#[test]
fn numpy_sections_and_admonitions_produce_their_descriptions() {
    let doc = "Summary.\n\nParameters\n----------\nx : int\n    The x.\ny\n    The y.\n\nReturns\n-------\nint\n    The sum.\n\nNotes\n-----\nAn admonition.\n";
    assert_eq!(
        texts_of(doc, Style::MkdocstringsNumpy),
        ["An admonition.", "Notes", "Summary.", "The sum.", "The x.", "The y."]
    );
    assert_eq!(
        texts_of("Summary.\n\nDeprecated\n----------\n1.2\n    Use g.\n", Style::MkdocstringsNumpy),
        ["Summary.", "Use g."]
    );
}

#[test]
fn sphinx_fields_produce_their_descriptions_and_no_type() {
    let doc = "Summary.\n\n:param x: The x.\n    More.\n:type x: int\n:returns: The sum.\n:rtype: int\n:raises ValueError: Bad.\n";
    assert_eq!(texts_of(doc, Style::MkdocstringsSphinx), ["Bad.", "Summary.", "The sum.", "The x.\nMore."]);
}

#[test]
fn an_item_that_the_parser_skips_is_prose() {
    assert_eq!(
        texts_of("Summary.\n\nArgs:\n    x no colon here\n", Style::MkdocstringsGoogle),
        ["Summary.", "x no colon here"]
    );
}

struct DocSummary {
    prose: String,
    skipped_lines: Vec<usize>,
}

/// Returns the prose and the skipped line numbers that the reader produces for the module docstring `doc`.
fn read_doc(doc: &str, style: Style) -> DocSummary {
    let source = format!("\"\"\"{doc}\"\"\"\n");
    let lines: Vec<&str> = source.lines().collect();
    let comments = comments_with_named("a.py", &source, Some(style)).unwrap_or_default();
    let Some(comment) = comments.first() else {
        return DocSummary { prose: String::new(), skipped_lines: Vec::new() };
    };
    let output = read(comment, style, &lines);
    let prose = output
        .blocks
        .iter()
        .flat_map(|block| block.runs.iter())
        .filter(|run| run.kind == crate::parse::ir::blocks::Kind::Prose)
        .map(|run| run.text.as_str())
        .collect::<Vec<_>>()
        .join("|");
    DocSummary { prose, skipped_lines: output.skips.keys().map(|line_number| line_number.get()).collect() }
}

#[test]
fn the_title_of_an_admonition_is_a_heading_and_the_type_is_the_title_when_none_follows() {
    let scopes = |doc: &str, style: Style| -> Vec<(Scope, String)> {
        let source = format!("\"\"\"{doc}\"\"\"\n");
        let lines: Vec<&str> = source.lines().collect();
        let comments = comments_with_named("a.py", &source, Some(style)).unwrap_or_default();
        read(&comments[0], style, &lines)
            .blocks
            .iter()
            .map(|block| (block.scope, block.runs.iter().map(|run| run.text.as_str()).collect()))
            .collect()
    };
    let doc = "Summary.\n\nCommon Causes:\n    A body.\n\nNote: A title\n    Another body.\n";
    assert_eq!(
        scopes(doc, Style::MkdocstringsGoogle),
        [
            (Scope::Paragraph, "Summary.".to_string()),
            (Scope::Heading(1), "Common Causes".to_string()),
            (Scope::Paragraph, "A body.".to_string()),
            (Scope::Heading(1), "A title".to_string()),
            (Scope::Paragraph, "Another body.".to_string()),
        ]
    );
    assert_eq!(
        scopes("Summary.\n\nCommon Causes\n-------------\nA body.\n", Style::MkdocstringsNumpy),
        [
            (Scope::Paragraph, "Summary.".to_string()),
            (Scope::Heading(1), "Common Causes".to_string()),
            (Scope::Paragraph, "A body.".to_string()),
        ]
    );
}

#[test]
fn a_cross_reference_retains_its_text_and_drops_its_identifier() {
    let summary = read_doc("See [the model][pydantic.BaseModel] and [Field][].\n", Style::MkdocstringsGoogle);
    assert!(summary.prose.contains("the model") && summary.prose.contains("Field"), "{}", summary.prose);
    assert!(!summary.prose.contains("pydantic.BaseModel"), "{}", summary.prose);
}

#[test]
fn an_admonition_of_python_markdown_is_standard_markdown() {
    let summary = read_doc("Summary.\n\n!!! note \"Title\"\n    Inside.\n\nAfter.\n", Style::MkdocstringsGoogle);
    assert!(summary.prose.contains("!!! note \"Title\"") && summary.prose.contains("Inside."), "{}", summary.prose);
    let summary = read_doc("Summary.\n\n/// note | Title\nInside.\n///\n\nAfter.\n", Style::MkdocstringsGoogle);
    assert!(summary.prose.contains("/// note | Title") && summary.prose.contains("Inside."), "{}", summary.prose);
}

#[test]
fn a_fence_in_a_text_is_code() {
    let summary = read_doc("Summary.\n\n```\n!!! note\n    code\n```\n", Style::MkdocstringsGoogle);
    assert!(summary.skipped_lines.contains(&4), "{:?}", summary.skipped_lines);
}

#[test]
fn a_doctest_of_examples_is_code() {
    let summary = read_doc("Summary.\n\nExamples:\n    Text.\n\n    >>> f(1)\n    2\n", Style::MkdocstringsGoogle);
    assert!(summary.prose.contains("Text.") && !summary.prose.contains("f(1)"), "{}", summary.prose);
    assert!(summary.skipped_lines.contains(&6) && summary.skipped_lines.contains(&7), "{:?}", summary.skipped_lines);
}
