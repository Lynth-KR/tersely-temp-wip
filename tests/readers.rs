// SPDX-License-Identifier: MIT
//! This test enforces one form across the pages of the readers of doc comments.
//!
//! Each page has the same sections in the same order.
//! Each table of the parts of a format has the same columns.
//! The kind of a part and its scope are values from fixed lists, so a sentence in such a cell fails the test.
//! A sentence in the cell of a part or of a source fails it too, because a table contains values only.

use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;

type TestResult<T = ()> = Result<T, Box<dyn Error>>;

/// These are the sections of each page, in their order.
/// The sections of a format of its own appear between `The text of a comment` and `What each part becomes`.
const SECTIONS: &[&str] = &[
    "What the reader derives from the source",
    "Which comments are doc comments",
    "The text of a comment",
    "What each part becomes",
    "Patches",
    "Quirks",
    "Settings of a project",
];

/// This is the section after which the sections of a format of its own can appear.
const OWN_AFTER: &str = "The text of a comment";

/// This is the section that contains the tables of the parts.
const PARTS: &str = "What each part becomes";

/// This is the header row of each table of the parts.
const HEADER: &str = "| Part | Becomes | Scope | Source |";

/// These are the values of the column `Becomes`: the kinds of a part, and nothing else.
const BECOMES: &[&str] = &["`Prose`", "`Dropped`", "`Masked`", "`Break(Soft)`", "`Break(Hard)`", "No block"];

/// This matches the value of the column `Scope`: nothing, or scopes that `, ` and ` or ` join.
static SCOPE: LazyLock<Regex> = LazyLock::new(|| {
    let one = r"(?:`Paragraph`|`Heading\((?:[1-6]|level)\)`|`ListItem`|`BlockQuote`|`AltText`|Inherited)";
    regex(&format!(r"^(?:{one}(?:(?:, | or |, or ){one})*)?$"))
});

/// This matches the end of a sentence and the start of the next.
static SENTENCE: LazyLock<Regex> = LazyLock::new(|| regex(r"[.!?] +[A-Z]"));

/// This matches a code span.
static CODE: LazyLock<Regex> = LazyLock::new(|| regex(r"`[^`]*`"));

/// This matches an inline link, whose text names a section such as `Masked`.
static LINK: LazyLock<Regex> = LazyLock::new(|| regex(r"\[[^\]]*\]\([^)]*\)"));

/// This matches a kind that appears outside backticks: `Dropped` and `Masked` anywhere, `Prose` after a word.
static BARE_KIND: LazyLock<Regex> = LazyLock::new(|| regex(r"\b(?:Dropped|Masked)\b|[a-z,] Prose\b"));

#[expect(clippy::expect_used, reason = "the patterns of this test are static")]
fn regex(pattern: &str) -> Regex {
    Regex::new(pattern).expect("a static pattern compiles")
}

#[derive(Debug, PartialEq, Eq)]
struct Departure {
    line_number: usize,
    message: String,
}

struct SectionHeading<'a> {
    line_number: usize,
    name: &'a str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TableKind {
    Parts,
    Other,
}

fn reader_pages() -> TestResult<Vec<PathBuf>> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/parse/doc_comments");
    let mut pages = Vec::new();
    for entry in fs::read_dir(&root)? {
        let page = entry?.path().join("README.md");
        if page.is_file() {
            pages.push(page);
        }
    }
    pages.sort();
    Ok(pages)
}

/// Returns the cells of the table row `line`, split at each `|` that no `\` escapes.
fn row_cells(line: &str) -> Vec<String> {
    let inner = line.trim().trim_start_matches('|').trim_end_matches('|');
    let mut cells = vec![String::new()];
    let mut is_escaped = false;
    for ch in inner.chars() {
        if ch == '|' && !is_escaped {
            cells.push(String::new());
        } else if let Some(cell) = cells.last_mut() {
            cell.push(ch);
        }
        is_escaped = ch == '\\';
    }
    cells.into_iter().map(|cell| cell.trim().to_string()).collect()
}

/// Returns each departure of the page `text` from the form, with its line number.
fn departures(text: &str) -> Vec<Departure> {
    let mut found_departures = Vec::new();
    let lines: Vec<&str> = text.lines().collect();
    if !lines.first().is_some_and(|line| line.starts_with("# ")) {
        found_departures.push(Departure { line_number: 1, message: "the page opens with no title".to_string() });
    }
    let mut in_code_fence = false;
    let mut current_section: Option<&str> = None;
    let mut sections: Vec<SectionHeading<'_>> = Vec::new();
    let mut active_table: Option<TableKind> = None;
    for (index, &line) in lines.iter().enumerate() {
        let line_number = index + 1;
        if line.trim_start().starts_with("```") || line.trim_start().starts_with("~~~") {
            in_code_fence = !in_code_fence;
            continue;
        }
        if in_code_fence {
            continue;
        }
        if let Some(name) = line.strip_prefix("## ") {
            current_section = Some(name);
            sections.push(SectionHeading { line_number, name });
            active_table = None;
            continue;
        }
        if line.starts_with('|') {
            let cells = row_cells(line);
            let Some(table_kind) = active_table else {
                let is_parts_table = current_section == Some(PARTS) || cells.iter().any(|cell| cell == "Becomes");
                active_table = Some(if is_parts_table { TableKind::Parts } else { TableKind::Other });
                if current_section.is_none() {
                    found_departures.push(Departure {
                        line_number,
                        message: "a table stands before the first section".to_string(),
                    });
                }
                if is_parts_table && (line.trim() != HEADER || current_section != Some(PARTS)) {
                    found_departures.push(Departure {
                        line_number,
                        message: format!("a table of the parts has the header `{HEADER}` in `{PARTS}`"),
                    });
                }
                continue;
            };
            if table_kind == TableKind::Parts
                && !cells.iter().all(|cell| cell.chars().all(|ch| matches!(ch, '-' | ':')))
            {
                found_departures
                    .extend(row_departures(&cells).into_iter().map(|message| Departure { line_number, message }));
            }
            continue;
        }
        active_table = None;
        let trimmed = line.trim_start();
        if trimmed.starts_with("<!--") || (trimmed.starts_with('[') && trimmed.contains("]: ")) {
            continue;
        }
        let stripped_line = LINK.replace_all(&CODE.replace_all(line, "C"), "L").into_owned();
        if let Some(kind_match) = BARE_KIND.find(&stripped_line) {
            let kind = kind_match.as_str().trim_start_matches(|ch: char| !ch.is_ascii_uppercase());
            found_departures
                .push(Departure { line_number, message: format!("the kind `{kind}` stands outside backticks") });
        }
    }
    found_departures.extend(section_departures(&sections));
    found_departures
}

/// Returns the departures of the cells of a row of a table of the parts.
fn row_departures(cells: &[String]) -> Vec<String> {
    let [part, becomes, scope, source] = cells else {
        return vec![format!("the row has {} cells, not 4", cells.len())];
    };
    let mut messages = Vec::new();
    if !BECOMES.contains(&becomes.as_str()) {
        messages.push(format!("`{becomes}` is no value of `Becomes`: {}", BECOMES.join(", ")));
    }
    if !SCOPE.is_match(scope) {
        messages.push(format!("`{scope}` is no value of `Scope`"));
    }
    for (column, cell) in [("Part", part), ("Source", source)] {
        let without_code = CODE.replace_all(cell, "C");
        if SENTENCE.is_match(&without_code) || without_code.ends_with('.') {
            messages.push(format!("the cell of `{column}` holds a sentence: {cell}"));
        }
    }
    messages
}

/// Returns the departures of the sections of a page from `SECTIONS`.
fn section_departures(sections: &[SectionHeading<'_>]) -> Vec<Departure> {
    let mut found_departures = Vec::new();
    let standard_sections: Vec<&str> =
        sections.iter().map(|heading| heading.name).filter(|name| SECTIONS.contains(name)).collect();
    if standard_sections != SECTIONS {
        found_departures.push(Departure {
            line_number: 1,
            message: format!("the sections are {standard_sections:?}, not {SECTIONS:?}"),
        });
    }
    let index_of = |wanted: &str| sections.iter().position(|heading| heading.name == wanted);
    let (Some(own_after_index), Some(parts_index)) = (index_of(OWN_AFTER), index_of(PARTS)) else {
        return found_departures;
    };
    for (index, heading) in sections.iter().enumerate() {
        if !(SECTIONS.contains(&heading.name) || own_after_index < index && index < parts_index) {
            found_departures.push(Departure {
                line_number: heading.line_number,
                message: format!("the section `{}` stands outside `{OWN_AFTER}` .. `{PARTS}`", heading.name),
            });
        }
    }
    found_departures
}

/// Returns the departures of each page, as `path:line: message`.
fn format_departures(pages: &[PathBuf], root: &Path) -> TestResult<Vec<String>> {
    let mut report_lines = Vec::new();
    for page in pages {
        let text = fs::read_to_string(page)?;
        let display_path = page.strip_prefix(root)?.display().to_string();
        report_lines.extend(
            departures(&text)
                .into_iter()
                .map(|departure| format!("{display_path}:{}: {}", departure.line_number, departure.message)),
        );
    }
    Ok(report_lines)
}

#[test]
fn each_page_of_a_reader_has_the_form_of_the_others() -> TestResult {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let formatted_departures = format_departures(&reader_pages()?, &root)?;
    assert!(
        formatted_departures.is_empty(),
        "{} departures from the form of a page:\n{}",
        formatted_departures.len(),
        formatted_departures.join("\n")
    );
    Ok(())
}

#[test]
fn departures_reports_each_kind_of_departure() {
    let valid_page = "# T\n\n## What the reader derives from the source\n\n## Which comments are doc comments\n\n\
                      ## The text of a comment\n\n## Own\n\n## What each part becomes\n\n\
                      | Part | Becomes | Scope | Source |\n|---|---|---|---|\n\
                      | The summary | `Prose` | `Paragraph` or `ListItem` | [summary] |\n\
                      | A name | `Masked` | | [names], `f` of `a.c` 1.0 |\n\
                      | The body | `Prose` | Inherited | [body] |\n\n\
                      ## Patches\n\nNone.\n\n## Quirks\n\nNone.\n\n## Settings of a project\n\nNone.\n";
    assert_eq!(departures(valid_page), Vec::new());
    let invalid_page = valid_page
        .replace("| The summary | `Prose` |", "| The summary. It is | Prose |")
        .replace("| Inherited |", "| That of its place |")
        .replace("## Own", "## Patches\n\nThe tag is Dropped here, as [Masked](#masked) says.\n\n## Own");
    let messages: Vec<String> = departures(&invalid_page).into_iter().map(|departure| departure.message).collect();
    assert_eq!(messages.len(), 5, "{messages:#?}");
}
