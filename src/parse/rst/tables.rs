// SPDX-License-Identifier: MIT
//! This module ports the part of `Body.isolate_grid_table` and `Body.isolate_simple_table` in
//! `docutils/parsers/rst/states.py` (docutils 0.23.1) that finds where a table ends.
//!
//! A table produces no block, so the reader needs the lines that the table spans and whether a blank line follows it.
//! `tableparser.py` reads the cells of the table, which the reader omits.
//! A table that `tableparser.py` rejects is a system message in docutils and a table here, and both produce no block.

use super::statemachine::Machine;
use super::states::PATTERNS;
use crate::parse::pytext::{char_len, is_blank, strip};

/// This constant is the character that docutils inserts after each wide character so that the columns of a table align.
/// It is `double_width_pad_char` of `Body`, which `TableParser` defines as a null.
const PAD: char = '\0';

/// Pads the text `line` after each character of East Asian width `W` or `F`, as `StringList.pad_double_width` does.
fn pad_double_width(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    for c in line.chars() {
        out.push(c);
        if super::unicode::is_wide(c) {
            out.push(PAD);
        }
    }
    out
}

impl Machine<'_> {
    /// Ports `Body.isolate_grid_table` (`parsers/rst/states.py`, line 1817).
    /// It returns `blank_finish`, and the machine stops on the last line of the table.
    /// The checks of the borders only decide whether the lines are a table.
    /// docutils reports the lines of a table that fails them as an error, so the reader needs only where the machine
    /// stops.
    pub(super) fn isolate_grid_table(&mut self) -> bool {
        let mut blank_finish = true;
        let (block, unexpected) = self.get_text_block(true);
        if unexpected {
            blank_finish = false;
        }
        let mut block: Vec<String> = block.data.iter().map(|line| pad_double_width(&line.text)).collect();
        let width = block.first().map_or(0, |line| char_len(strip(line)));
        let mut i = 0;
        while i < block.len() {
            block[i] = strip(&block[i]).to_string();
            if !block[i].starts_with(['+', '|']) {
                blank_finish = false;
                self.previous_line(i64::try_from(block.len() - i).unwrap_or(0));
                block.truncate(i);
                break;
            }
            i += 1;
        }
        let top = &PATTERNS.grid_table_top_pat;
        let bottom_ok = block.last().is_some_and(|last| top.is_match(last).unwrap_or(false));
        if !bottom_ok {
            // The bottom border can appear earlier, with other lines after it.
            let mut found = false;
            let mut i = block.len().saturating_sub(2);
            while i > 1 {
                if top.is_match(&block[i]).unwrap_or(false) {
                    self.previous_line(i64::try_from(block.len() - i + 1).unwrap_or(0));
                    block.truncate(i + 1);
                    blank_finish = false;
                    found = true;
                    break;
                }
                i -= 1;
            }
            if !found {
                return blank_finish;
            }
        }
        // The check of the right border only distinguishes a table from an error message.
        // The machine stops on the same line for both, so the reader omits the check.
        let _ = width;
        blank_finish
    }

    /// Ports `Body.isolate_simple_table` (`parsers/rst/states.py`, line 1858).
    /// The width of the top border is `len(lines[start].strip())` in characters, before the padding of wide characters.
    /// The original does that (`states.py`, line 1862), and so does the reader.
    /// It returns `blank_finish`, and the machine stops on the last line of the table.
    #[expect(clippy::let_underscore_must_use, reason = "the line that next_line reaches is in the table, so it exists")]
    pub(super) fn isolate_simple_table(&mut self) -> bool {
        let start = usize::try_from(self.line_offset).unwrap_or(0);
        let lines = self.input_lines.clone();
        let limit = lines.len() - 1;
        let toplen = char_len(strip(&lines.data[start].text));
        let border = &PATTERNS.simple_table_border_pat;
        let mut found = 0;
        let mut found_at = None;
        let mut i = start + 1;
        let end = loop {
            if i > limit {
                // The loop ended without finding a bottom border (the `else` of the `while` in the original).
                let _ = self.next_line(
                    i64::try_from(match found_at {
                        Some(at) => at - start,
                        None => i - start - 1,
                    })
                    .unwrap_or(0),
                );
                return found == 0;
            }
            let line = &lines.data[i].text;
            if border.is_match(line).unwrap_or(false) {
                if char_len(strip(line)) != toplen {
                    let _ = self.next_line(i64::try_from(i - start).unwrap_or(0));
                    return i == limit || is_blank(&lines.data[i + 1].text);
                }
                found += 1;
                found_at = Some(i);
                if found == 2 || i == limit || is_blank(&lines.data[i + 1].text) {
                    break i;
                }
            }
            i += 1;
        };
        let _ = self.next_line(i64::try_from(end - start).unwrap_or(0));
        end == limit || is_blank(&lines.data[end + 1].text)
    }
}
