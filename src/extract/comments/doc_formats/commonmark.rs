// SPDX-License-Identifier: MIT
//! The readers of Markdown doc comments share the width of the indent of a row and the removal of an indent.

use crate::extract::comments::doc_formats::Row;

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extract::document::places_of;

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
}
