// SPDX-License-Identifier: MIT
//! This module reads the code blocks and the link definitions in Markdown doc comments.

use std::sync::LazyLock;

use regex::Regex;

use crate::comments::doc_formats::{Role, Row};
use crate::text::{Tags, label_of, match_tag};

static FENCE_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"\A( *)(`{3,}|~{3,})(.*)\z"));

static ITEM_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"\A {0,3}(?:[-*+]|\d{1,9}[.)])(?:\s|\z)"));

/// Matches the fence regex against `trimmed`, after a check that skips the regex for a row that cannot hold a fence.
fn fence_captures(trimmed: &str) -> Option<regex::Captures<'_>> {
    trimmed.trim_start_matches(' ').starts_with(['`', '~']).then(|| FENCE_RE.captures(trimmed)).flatten()
}

/// Removes the leading whitespace indent shared by all non-blank rows.
pub(crate) fn unindent(rows: &mut [Row]) {
    let common = rows.iter().filter(|row| !row.blank()).map(Row::indent).min().unwrap_or(0);
    if common == 0 {
        return;
    }
    for row in rows.iter_mut() {
        row.trim_leading(common);
    }
}

/// Reports whether a tag or label of the project starts `text`.
pub(crate) fn project_tag(text: &str, tags: &Tags) -> bool {
    label_of(text, tags).is_some() || match_tag(text).is_some_and(|tag| tags.contains(tag.name))
}

/// Computes the column width of leading spaces and tabs up to the first text character.
pub(crate) fn indent_of(text: &str) -> usize {
    let mut width = 0usize;
    for ch in text.chars() {
        match ch {
            ' ' => width += 1,
            '\t' => width += 4 - (width % 4),
            _ => break,
        }
    }
    width
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BlockState {
    Closed,
    Open,
    Indented,
}

/// This classifier keeps state across the rows and marks fenced code and indented code.
/// It copies a few patterns of CommonMark into a line-by-line state machine, so its block structure is approximate.
/// The readers whose doc tool parses the body as CommonMark use `cmark::body_roles` instead.
/// The other readers keep this classifier until each gets a port of its own tool.
/// Those tools are Scaladoc, Doxygen, `LuaCATS`, and YARD (`RDoc`).
pub(crate) struct MarkdownCode<'a> {
    tags: Option<&'a Tags>,
    width: usize,
    margin: Option<usize>,
    fence: Option<(char, usize)>,
    in_list: bool,
    block: BlockState,
}

impl<'a> MarkdownCode<'a> {
    /// Creates a tracker with no project tags.
    /// It reads code that needs four columns of indent from a margin of zero.
    pub(crate) fn plain() -> Self {
        Self { tags: None, width: 4, margin: Some(0), fence: None, in_list: false, block: BlockState::Open }
    }

    /// Makes a row that opens with a tag of the project no code.
    pub(crate) fn tags(mut self, tags: &'a Tags) -> Self {
        self.tags = Some(tags);
        self
    }

    /// Sets the number of columns that an indent needs to make code.
    pub(crate) fn indent(mut self, width: usize) -> Self {
        self.width = width;
        self
    }

    /// Takes the margin from the first row that is not blank, instead of zero.
    pub(crate) fn margin_from_first_row(mut self) -> Self {
        self.margin = None;
        self
    }

    /// Updates block state from a row that another rule already decided.
    pub(crate) fn settle(&mut self, row: &Row) {
        self.block = if row.blank() || row.role == Some(Role::Code) { BlockState::Open } else { BlockState::Closed };
    }

    /// Advances by one row and returns `Some(Role::Code)` or `None`.
    pub(crate) fn step(&mut self, row: &Row, indented: bool) -> Option<Role> {
        let text = &row.text;
        let trimmed = text.trim_end();
        if let Some((fence_ch, fence_len)) = self.fence {
            if let Some(close) = fence_captures(trimmed)
                && let (Some(run), Some(info)) = (close.get(2), close.get(3))
                && run.as_str().starts_with(fence_ch)
                && run.as_str().len() >= fence_len
                && info.as_str().is_empty()
            {
                self.fence = None;
            }
            return Some(Role::Code);
        }
        if row.blank() {
            self.block = BlockState::Open;
            return None;
        }
        let size = indent_of(text);
        let margin = *self.margin.get_or_insert(size);
        if let Some(opening) = fence_captures(trimmed)
            && let (Some(run), Some(info)) = (opening.get(2), opening.get(3))
            && let Some(ch) = run.as_str().chars().next()
            && (size < 4 || self.in_list)
            && !(ch == '`' && info.as_str().contains('`'))
        {
            self.fence = Some((ch, run.as_str().len()));
            self.block = BlockState::Closed;
            return Some(Role::Code);
        }
        if indented
            && size >= margin.saturating_add(self.width)
            && !self.in_list
            && self.block != BlockState::Closed
            && !self.tags.is_some_and(|t| project_tag(text, t))
        {
            self.block = BlockState::Indented;
            return Some(Role::Code);
        }
        if ITEM_RE.is_match(text) {
            self.in_list = true;
        } else if self.block == BlockState::Open && size < margin.saturating_add(2) {
            // After a blank line, CommonMark ends a list at a line with less indent than the text of its item.
            // In the shortest item, `- foo`, that text starts 2 columns after the start of the marker.
            // Without a blank line, the line joins the paragraph of the item, so the list continues.
            self.in_list = false;
        }
        self.block = BlockState::Closed;
        None
    }

    /// Advances by one row and reports whether the line is code.
    pub(crate) fn reads(&mut self, row: &Row, indented: bool) -> bool {
        self.step(row, indented) == Some(Role::Code)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::places_of;

    fn row(number: usize, text: &str) -> Row {
        let cols = places_of(text, 0);
        Row::new(number, text.to_string(), cols, "///")
    }

    #[test]
    fn indent_of_counts_spaces_and_tab_stops() {
        assert_eq!(indent_of("text"), 0);
        assert_eq!(indent_of("  text"), 2);
        assert_eq!(indent_of("\ttext"), 4);
        assert_eq!(indent_of(" \ttext"), 4);
        assert_eq!(indent_of("    \ttext"), 8);
    }

    #[test]
    fn unindent_preserves_unicode_columns() {
        let mut rows = vec![row(1, "  \u{03b1}."), row(2, ""), row(3, "    \u{03b2}.")];
        unindent(&mut rows);
        assert_eq!(rows[0].text, "\u{03b1}.");
        assert_eq!(rows[0].columns, places_of("\u{03b1}.", 2));
        assert_eq!(rows[1].text, "");
        assert_eq!(rows[1].columns, Vec::new());
        assert_eq!(rows[2].text, "  \u{03b2}.");
        assert_eq!(rows[2].columns, places_of("  \u{03b2}.", 2));
    }

    #[test]
    fn markdown_code_handles_fences_indents_and_lists() {
        let rows = vec![
            row(1, "Intro."),
            row(2, ""),
            row(3, "    let x = 1;"),
            row(4, ""),
            row(5, " - item one"),
            row(6, "    not code inside list"),
            row(7, "```rust"),
            row(8, "fn f() {}"),
            row(9, "```"),
            row(10, ""),
            row(11, "After."),
        ];
        let mut code = MarkdownCode::plain();
        let roles: Vec<Option<Role>> = rows.iter().map(|row| code.step(row, true)).collect();
        let code = Some(Role::Code);
        assert_eq!(roles, [None, None, code, None, None, None, code, code, code, None, None]);
    }

    #[test]
    fn margin_none_avoids_underflow_on_shallower_lines() {
        let mut code = MarkdownCode::plain().margin_from_first_row();
        assert_eq!(code.step(&row(1, "    base"), true), None);
        assert_eq!(code.step(&row(2, ""), true), None);
        assert_eq!(code.step(&row(3, "zero"), true), None);
        assert_eq!(code.step(&row(4, ""), true), None);
        assert_eq!(code.step(&row(5, "        code"), true), Some(Role::Code));
    }

    fn roles(texts: &[&str], indent: usize, margin: Option<usize>) -> Vec<Option<Role>> {
        let code = MarkdownCode::plain().indent(indent);
        let mut code = if margin.is_none() { code.margin_from_first_row() } else { code };
        texts.iter().enumerate().map(|(number, text)| code.step(&row(number + 1, text), true)).collect()
    }

    fn plain_roles(texts: &[&str]) -> Vec<Option<Role>> {
        roles(texts, 4, Some(0))
    }

    #[test]
    fn a_fence_closes_only_at_a_fence_of_its_mark_that_is_not_shorter_and_has_no_text() {
        let code = Some(Role::Code);
        assert_eq!(plain_roles(&["````", "```", "text", "````", "after"]), [code, code, code, code, None]);
        assert_eq!(plain_roles(&["~~~", "```", "~~~ x", "~~~", "after"]), [code, code, code, code, None]);
    }

    #[test]
    fn a_fence_with_a_backtick_in_its_info_string_is_no_fence() {
        assert_eq!(plain_roles(&["``` a`b", "text"]), [None, None]);
    }

    #[test]
    fn a_fence_has_at_most_three_spaces_of_indent() {
        let code = Some(Role::Code);
        assert_eq!(plain_roles(&["   ```", "x", "```", "y"]), [code, code, code, None]);
        assert_eq!(plain_roles(&["text", "", "    ```", "x"]), [None, None, code, None]);
    }

    #[test]
    fn an_indent_of_four_spaces_or_a_tab_starts_code_after_a_blank_line_only() {
        let code = Some(Role::Code);
        assert_eq!(
            plain_roles(&["text", "    no", "", "    yes", "    more", "text"]),
            [None, None, None, code, code, None]
        );
        assert_eq!(plain_roles(&["text", "", "\tyes"]), [None, None, code]);
        assert_eq!(plain_roles(&["text", "", "   no"]), [None, None, None]);
    }

    #[test]
    fn the_indent_that_starts_code_counts_from_the_margin_of_the_text() {
        assert_eq!(roles(&["   text", "", "     yes"], 1, None), [None, None, Some(Role::Code)]);
        assert_eq!(roles(&["   text", "", "    no"], 4, None), [None, None, None]);
    }
}
