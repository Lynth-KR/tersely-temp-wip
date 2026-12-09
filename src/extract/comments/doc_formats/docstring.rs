// SPDX-License-Identifier: MIT AND BSD-2-Clause
//! This module reads Python docstrings in `google`, `numpy`, and `sphinx` styles, as the doc tools read them.
//! `prepare_docstring` of Sphinx removes the indent.
//! Napoleon turns the `google` and the `numpy` styles into `reStructuredText`, and docutils reads the result.
//! `napoleon.rs` and `rst.rs` port these tools, and `directives.rs` holds the directives that they know.

mod directives;
mod line;
mod napoleon;
mod rst;

use std::sync::LazyLock;

use fancy_regex::Regex as FancyRegex;

use crate::extract::comments::doc_formats::inline::Edit;
use crate::extract::comments::doc_formats::{DocFormat, DocStyle, DocstringStyle, Edited, Role, Row};
use crate::extract::comments::extract::DOCSTRING;
use crate::extract::comments::extract::Language;
use crate::extract::text::{Tags, tag_of};
use line::{Line, expand_tabs, indent_chars};

/// This pattern matches the role `:name:` before a span in backquotes, as `Inliner.patterns.initial` of docutils does.
/// The role follows the start of the text or a character that opens an inline construct.
/// The name is a `simplename`, and text follows the backquote.
static ROLE_PREFIX_RE: LazyLock<FancyRegex> = LazyLock::new(|| {
    crate::extract::compile_fancy_regex(
        r#"(?<![^\s"'(\[{<\-/:\u{2018}\u{201C}\u{00AB}]):(?:[^\W_])+(?:[-._+:](?:[^\W_])+)*:(?=`[^`\s])"#,
    )
});

/// This pattern matches the role after a span in backquotes, as `Inliner.patterns.interpreted_or_phrase_ref` does.
static ROLE_SUFFIX_RE: LazyLock<FancyRegex> = LazyLock::new(|| {
    crate::extract::compile_fancy_regex(
        r#"(?<=[^\s`\\])`(:(?:[^\W_])+(?:[-._+:](?:[^\W_])+)*:)(?=$|[\s.,:;!?)\]}>"'/\-])"#,
    )
});

/// Removes `reStructuredText` roles of interpreted text while keeping `columns`.
fn drop_roles(text: &str, columns: &[Option<u32>]) -> Option<Edited> {
    let mut edit = Edit::new(text, columns);
    let mut spans: Vec<(usize, usize)> =
        ROLE_PREFIX_RE.find_iter(text).flatten().map(|found| (found.start(), found.end())).collect();
    for caps in ROLE_SUFFIX_RE.captures_iter(text).flatten() {
        if let Some(role) = caps.get(1)
            && text[..role.start()].contains('`')
            && text[..role.start().saturating_sub(1)].matches('`').count() % 2 == 1
        {
            spans.push((role.start(), role.end()));
        }
    }
    spans.sort_unstable();
    for (start, end) in spans {
        edit.keep(start);
        edit.drop(end);
    }
    edit.done()
}

/// Expands the tabs of each row and removes the indent that the rows share.
/// This follows `prepare_docstring` in `sphinx/util/docstrings.py`.
/// It expands the tabs with `s.expandtabs(8)`, and it takes the margin of the lines after the first.
/// It strips the first line.
fn prepare(rows: &mut [Row]) {
    for row in rows.iter_mut() {
        if let Some((text, columns)) = expand_tabs(&row.text, &row.columns) {
            row.text = text;
            row.columns = columns;
        }
    }
    let Some((first, rest)) = rows.split_first_mut() else {
        return;
    };
    let lead = first.text.len() - first.text.trim_start().len();
    first.trim_leading(lead);
    let margin = rest.iter().filter(|row| !row.blank()).map(|row| indent_chars(&row.text)).min().unwrap_or(0);
    for row in rest {
        let cut = row.text.char_indices().nth(margin).map_or(row.text.len(), |(at, _)| at);
        row.trim_leading(cut);
    }
}

/// Classifies every non-blank line of a Python docstring as prose, markup, or code.
fn read_docstring<F>(rows: &mut [Row], style: DocstringStyle, is_tag: F)
where
    F: FnMut(&str) -> bool,
{
    prepare(rows);
    let lines: Vec<Line> = rows.iter().enumerate().map(|(index, row)| Line::source(index, &row.text)).collect();
    let lines = match style {
        DocstringStyle::Sphinx => lines,
        DocstringStyle::Google => napoleon::convert(lines, false),
        DocstringStyle::Numpy => napoleon::convert(lines, true),
    };
    // Napoleon takes some text of a row into the name or the type of a field.
    // That text is in no line, so it is no prose.
    // A row whose line starts in the middle of it holds the markup of napoleon before that place.
    let mut first_place: Vec<Option<usize>> = vec![None; rows.len()];
    for line in &lines {
        if let Some(row) = line.row
            && line.text.len() > line.synth
            && let Some(slot) = first_place.get_mut(row)
            && slot.is_none()
        {
            *slot = Some(line.first_place());
        }
    }
    rst::read(rows, &lines, is_tag);
    for (row, place) in rows.iter_mut().zip(first_place) {
        if row.role.is_some() || row.blank() {
            continue;
        }
        match place {
            None => row.markup(),
            Some(start) if !row.text[..start.min(row.text.len())].trim().is_empty() => row.prose_at(start),
            Some(_) => row.role = Some(Role::Prose),
        }
    }
}

pub(crate) struct Docstring;

impl DocFormat for Docstring {
    fn languages(&self) -> &'static [Language] {
        &[Language::Python]
    }

    fn markers(&self) -> &'static [&'static str] {
        &[DOCSTRING]
    }

    fn dedent(&self) -> bool {
        true
    }

    fn own_code(&self) -> bool {
        false
    }

    fn read(&self, rows: &mut [Row], tags: &Tags, style: DocStyle) {
        read_docstring(rows, style.docstring, |text| tag_of(text, tags).is_some());
    }

    fn clean(&self, text: &str, columns: &[Option<u32>]) -> Option<Edited> {
        drop_roles(text, columns)
    }
}

#[cfg(test)]
mod tests;
