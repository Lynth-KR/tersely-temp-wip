// SPDX-License-Identifier: MIT
//! This module defines a line of the input with the source place of each of its bytes.
//! The ports of Python tools call the Python string functions below on it.
//!
//! A tool such as docutils works on the strings of `str`, so its indents and offsets count characters and its
//! whitespace is `str.isspace`.
//! A line here retains the place of each byte next to its text, and the functions below count what Python counts.

use crate::parse::ir::map::Place;
use crate::text::position::{ByteInLine, LineNumber};

/// This enum indicates whether a byte originates from a tab of the source.
/// A tab of the source becomes spaces in the text that the parser reads, and the reader restores the tab in its runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tab {
    None,
    /// This variant marks the first space of the spaces that a tab became.
    Head,
    /// This variant marks each later space of those spaces.
    Tail,
}

/// A cell is what a byte of a line knows of its source.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Cell {
    pub(crate) place: Option<Place>,
    pub(crate) tab: Tab,
}

/// A line is a string of the input and the cell of each of its bytes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Line {
    pub(crate) text: String,
    pub(crate) cells: Vec<Cell>,
    /// This is the 1-based number of the source line, and 0 for a line that the reader creates.
    pub(crate) number: u32,
}

impl Line {
    /// Returns a `Line` for `text` of the source line `number`.
    /// The first byte of `text` is at `first` in that source line.
    pub(crate) fn source(text: &str, number: u32, first: ByteInLine) -> Self {
        let line = std::num::NonZeroU32::new(number).map(LineNumber::from);
        let mut cells = Vec::with_capacity(text.len());
        for (at, ch) in text.char_indices() {
            let place = line.map(|line| Place::new(line, first + at));
            cells.extend(std::iter::repeat_n(Cell { place, tab: Tab::None }, ch.len_utf8()));
        }
        Self { text: text.to_string(), cells, number }
    }

    /// Returns the part of the line from byte `from` to byte `to`.
    pub(crate) fn slice(&self, from: usize, to: usize) -> Self {
        let to = to.min(self.text.len());
        let from = from.min(to);
        Self { text: self.text[from..to].to_string(), cells: self.cells[from..to].to_vec(), number: self.number }
    }

    /// Returns the part of the line from byte `from` on.
    pub(crate) fn slice_from(&self, from: usize) -> Self {
        self.slice(from, self.text.len())
    }

    /// Returns the part of the line after its first `chars` characters, as `line[chars:]` of Python does.
    pub(crate) fn drop_chars(&self, chars: usize) -> Self {
        self.slice_from(byte_of_char(&self.text, chars))
    }

    /// Returns the line without its whitespace at the end, as `rstrip()` does.
    pub(crate) fn rstrip(&self) -> Self {
        self.slice(0, rstrip(&self.text).len())
    }

    /// Returns the line without its whitespace at both ends, as `strip()` does.
    pub(crate) fn strip(&self) -> Self {
        let end = rstrip(&self.text).len();
        let start = self.text.len() - lstrip(&self.text[..end]).len();
        self.slice(start, end)
    }

    /// Returns the line with each tab replaced by spaces up to the next multiple of 8 columns, as `expandtabs(8)` does.
    /// The first space of a tab retains the place of the tab, and so do the others.
    pub(crate) fn expand_tabs(&self) -> Self {
        if !self.text.contains('\t') {
            return self.clone();
        }
        let mut text = String::with_capacity(self.text.len() + 8);
        let mut cells = Vec::with_capacity(self.text.len() + 8);
        let mut column = 0usize;
        for (at, ch) in self.text.char_indices() {
            let cell = self.cells[at];
            match ch {
                '\t' => {
                    let spaces = 8 - column % 8;
                    for step in 0..spaces {
                        text.push(' ');
                        cells.push(Cell { place: cell.place, tab: if step == 0 { Tab::Head } else { Tab::Tail } });
                    }
                    column += spaces;
                }
                '\n' | '\r' => {
                    column = 0;
                    text.push(ch);
                    cells.extend_from_slice(&self.cells[at..at + ch.len_utf8()]);
                }
                _ => {
                    column += 1;
                    text.push(ch);
                    cells.extend_from_slice(&self.cells[at..at + ch.len_utf8()]);
                }
            }
        }
        Self { text, cells, number: self.number }
    }
}

/// Reports whether `c` is whitespace for Python's `str.isspace`, which `strip`, `split` and `\s` use.
/// It is the `White_Space` property and the four separators of the C0 controls.
pub(crate) fn is_space(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

/// Returns `text` without its whitespace at the start, as `lstrip()` does.
pub(crate) fn lstrip(text: &str) -> &str {
    text.trim_start_matches(is_space)
}

/// Returns `text` without its whitespace at the end, as `rstrip()` does.
pub(crate) fn rstrip(text: &str) -> &str {
    text.trim_end_matches(is_space)
}

/// Returns `text` without its whitespace at both ends, as `strip()` does.
pub(super) fn strip(text: &str) -> &str {
    text.trim_matches(is_space)
}

/// Reports whether `text` has no character that `strip()` retains.
pub(crate) fn is_blank(text: &str) -> bool {
    text.chars().all(is_space)
}

/// Returns the words of `text` between runs of whitespace, as `split()` does.
pub(super) fn split_words(text: &str) -> Vec<&str> {
    text.split(is_space).filter(|word| !word.is_empty()).collect()
}

/// Returns the byte offset in `text` after its first `chars` characters, or its length when it has fewer.
pub(super) fn byte_of_char(text: &str, chars: usize) -> usize {
    text.char_indices().nth(chars).map_or(text.len(), |(at, _)| at)
}

/// Returns the number of characters of `text`, which is `len(text)` of Python.
pub(super) fn char_len(text: &str) -> usize {
    text.chars().count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tab_goes_to_the_next_multiple_of_8_columns_and_keeps_its_place() {
        let line = Line::source("a\tb\t\tc", 3, ByteInLine::new(4)).expand_tabs();
        assert_eq!(line.text, "a       b               c");
        assert_eq!(line.cells[1].tab, Tab::Head);
        assert_eq!(line.cells[2].tab, Tab::Tail);
        assert_eq!(line.cells[1].place, Some(Place::on(3, 5)));
        assert_eq!(line.cells[8].place, Some(Place::on(3, 6)));
    }

    #[test]
    fn python_whitespace_includes_the_separators_of_the_c0_controls() {
        assert!(is_space('\u{1c}') && is_space('\u{a0}') && is_space('\u{2028}'));
        assert!(!is_space('\u{200b}') && !is_space('a'));
        assert_eq!(strip("\u{1f} a b\u{a0}"), "a b");
    }

    #[test]
    fn an_offset_in_characters_is_a_byte_offset_of_the_text() {
        let line = Line::source("\u{e9}\u{e9}ab", 1, ByteInLine::ZERO);
        assert_eq!(line.drop_chars(2).text, "ab");
        assert_eq!(line.drop_chars(9).text, "");
    }
}
