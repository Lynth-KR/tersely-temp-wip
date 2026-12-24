// SPDX-License-Identifier: MIT
//! This module finds the rows of a plain comment that a table contains.
//! A delimiter row shows a table of Markdown, and the vertical projection of the blanks finds a table by its columns.
//!
//! A gutter is a run of 2 columns or more that is blank in each row of a window of rows.
//! Text appears to its left in one row or more, and to its right in two rows or more.
//! A column past the end of a row is blank.
//! The rows of a window that has a gutter form a table.
//!
//! The projection excludes the shapes that are not a table:
//! - The text of a head is not text to the left of a gutter.
//!   A head is a list marker, which a hanging indent follows.
//!   In a doc comment, a tag with its name is a head too, since the doc tool reads the text after it as prose.
//! - A cell that contains the same token in each row, such as `<BR>`, `|` or `%`, is a border.
//! - A gutter of 2 columns after `.`, `!` or `?` in each row with text to its left is the space between sentences.
//!
//! A table that one row overflows retains its gutter with tolerance.
//! An example is an option whose name extends past the column of the descriptions.
//! In a window of 3 rows or more, a third of the rows can put text in a column of the gutter.
//! Each such row contains a run of 2 blanks inside its text.
//! Two rows or more must then contain text on both sides of the gutter and none in it.

use std::ops::{Range, RangeInclusive};

use super::scan::{ColumnMask, MASK_COLUMNS, MASK_WORDS, RowScan, column_range_mask, expanded_columns};

/// `TOLERANCE_BIT_PLANES` is the number of bit planes of the counters of tolerance.
/// With this number of planes, the counters count up to 31 rows.
const TOLERANCE_BIT_PLANES: usize = 5;

/// This enum states whether gutter detection allows a subset of rows to overflow into the gutter.
#[derive(Clone, Copy, PartialEq, Eq)]
enum GutterTolerance {
    Strict,
    Tolerant,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ColumnBit {
    Clear,
    Set,
}

/// This struct contains the columns that the rows of a window occupy.
/// It also contains, for each column, the count of the rows that put a character there.
#[derive(Clone)]
struct RowWindow {
    occupied_columns: ColumnMask,
    /// This contains the columns where a row without a run of 2 blanks inside its text puts a character.
    gapless_row_columns: ColumnMask,
    /// These planes count, for each column, the rows that put a character there.
    /// Each plane contains one bit of the count, so one operation updates 64 columns.
    /// An array with one count for each column slows the judgment of a row by 3%.
    count_planes: [ColumnMask; TOLERANCE_BIT_PLANES],
    /// This contains the columns whose count exceeds the largest count that the planes can store.
    overflow_columns: ColumnMask,
    max_width: usize,
}

impl RowWindow {
    fn new() -> Self {
        Self {
            occupied_columns: [0; MASK_WORDS],
            gapless_row_columns: [0; MASK_WORDS],
            count_planes: [[0; MASK_WORDS]; TOLERANCE_BIT_PLANES],
            overflow_columns: [0; MASK_WORDS],
            max_width: 0,
        }
    }

    fn push_row(&mut self, row: &RowScan) {
        for word in 0..MASK_WORDS {
            let mut carry = row.ink[word];
            self.occupied_columns[word] |= carry;
            if !row.has_inner_gap {
                self.gapless_row_columns[word] |= carry;
            }
            for plane in &mut self.count_planes {
                let sum = plane[word] ^ carry;
                carry &= plane[word];
                plane[word] = sum;
            }
            self.overflow_columns[word] |= carry;
        }
        self.max_width = self.max_width.max(row.width);
    }

    /// Returns the columns where at most `max_overflow_rows` rows put a character, and each such row has an inner gap.
    fn tolerated_blank_columns(&self, max_overflow_rows: usize) -> ColumnMask {
        let max_overflow_rows = max_overflow_rows.min((1 << TOLERANCE_BIT_PLANES) - 1);
        let mut mask = [0u64; MASK_WORDS];
        for (word, bits) in mask.iter_mut().enumerate() {
            // This loop compares each count with `max_overflow_rows`, from the highest bit down.
            let (mut greater, mut equal) = (0u64, u64::MAX);
            for plane_index in (0..TOLERANCE_BIT_PLANES).rev() {
                let plane = self.count_planes[plane_index][word];
                if max_overflow_rows >> plane_index & 1 == 0 {
                    greater |= equal & plane;
                    equal &= !plane;
                } else {
                    equal &= plane;
                }
            }
            *bits = !greater & !self.overflow_columns[word] & !self.gapless_row_columns[word];
        }
        mask
    }
}

/// Returns the first column at or after `start_column` whose bit in `mask` matches `target`, or `MASK_COLUMNS`.
fn next_column_with_bit(mask: &ColumnMask, start_column: usize, target: ColumnBit) -> usize {
    let mut column = start_column;
    while column < MASK_COLUMNS {
        let word = column / 64;
        let bits = match target {
            ColumnBit::Set => mask[word],
            ColumnBit::Clear => !mask[word],
        } & (u64::MAX << (column % 64));
        if bits != 0 {
            return word * 64 + usize::try_from(bits.trailing_zeros()).unwrap_or(64);
        }
        column = (word + 1) * 64;
    }
    MASK_COLUMNS
}

/// Returns the columns of `blank_columns` that start a run of 2 blank columns or more.
fn gutter_start_columns(blank_columns: &ColumnMask) -> ColumnMask {
    let mut starts = [0u64; MASK_WORDS];
    for word in 0..MASK_WORDS {
        let after = blank_columns[word] >> 1 | blank_columns.get(word + 1).map_or(0, |next| next << 63);
        let before = blank_columns[word] << 1 | word.checked_sub(1).map_or(0, |previous| blank_columns[previous] >> 63);
        starts[word] = blank_columns[word] & after & !before;
    }
    starts
}

fn masks_overlap(first: &ColumnMask, second: &ColumnMask) -> bool {
    first.iter().zip(second).any(|(first_word, second_word)| first_word & second_word != 0)
}

/// This struct contains the rows of one comment and the columns of their texts, which a test of a border reads.
struct RowGrid<'a> {
    scans: &'a [Option<RowScan>],
    texts: &'a [&'a str],
    columns: Vec<Option<Vec<char>>>,
}

impl RowGrid<'_> {
    /// Returns the trimmed text of row `row_index` across `column_range`.
    fn cell(&mut self, row_index: usize, column_range: Range<usize>) -> String {
        let row_columns = self.columns[row_index].get_or_insert_with(|| expanded_columns(self.texts[row_index]));
        let clamped_end = column_range.end.min(row_columns.len());
        if column_range.start >= clamped_end {
            return String::new();
        }
        row_columns[column_range.start..clamped_end].iter().collect::<String>().trim().to_string()
    }

    fn has_gutter(&mut self, row_range: RangeInclusive<usize>, window: &RowWindow, tolerance: GutterTolerance) -> bool {
        let row_count = *row_range.end() - *row_range.start() + 1;
        let max_overflow_rows =
            if tolerance == GutterTolerance::Tolerant && row_count >= 3 { row_count / 3 } else { 0 };
        if tolerance == GutterTolerance::Tolerant && max_overflow_rows == 0 {
            return false;
        }
        let blank_columns = if max_overflow_rows > 0 {
            window.tolerated_blank_columns(max_overflow_rows)
        } else {
            window.occupied_columns.map(|bits| !bits)
        };
        let effective_width = window.max_width.min(MASK_COLUMNS);
        let starts = gutter_start_columns(&blank_columns);
        let mut column = 0;
        while column < effective_width {
            let gutter_start = next_column_with_bit(&starts, column, ColumnBit::Set);
            if gutter_start >= effective_width {
                return false;
            }
            let gutter_end = next_column_with_bit(&blank_columns, gutter_start, ColumnBit::Clear);
            column = gutter_end;
            if gutter_end < effective_width
                && self.is_valid_gutter(row_range.clone(), gutter_start..gutter_end, tolerance)
            {
                return true;
            }
        }
        false
    }

    fn is_valid_gutter(
        &mut self,
        row_range: RangeInclusive<usize>,
        gutter_columns: Range<usize>,
        tolerance: GutterTolerance,
    ) -> bool {
        let (mut left_rows, mut right_rows, mut clean_rows, mut all_follow_sentence_stop) =
            (Vec::new(), Vec::new(), 0usize, true);
        let gutter_mask = column_range_mask(gutter_columns.clone());
        let right_mask = column_range_mask(gutter_columns.end..MASK_COLUMNS);
        for row_index in row_range {
            let Some(scan) = &self.scans[row_index] else {
                continue;
            };
            let has_left_text =
                masks_overlap(&scan.ink, &column_range_mask(scan.head_end_column..gutter_columns.start));
            let has_right_text = masks_overlap(&scan.ink, &right_mask);
            if has_left_text {
                left_rows.push(row_index);
                all_follow_sentence_stop &= masks_overlap(
                    &scan.sentence_stops,
                    &column_range_mask(gutter_columns.start - 1..gutter_columns.start),
                );
            }
            if has_right_text {
                right_rows.push(row_index);
            }
            if has_left_text && has_right_text && !masks_overlap(&scan.ink, &gutter_mask) {
                clean_rows += 1;
            }
        }
        if left_rows.is_empty()
            || right_rows.len() < 2
            || (tolerance == GutterTolerance::Tolerant && clean_rows < 2)
            || (gutter_columns.len() == 2 && all_follow_sentence_stop)
        {
            return false;
        }
        !self.has_uniform_right_border(&right_rows, gutter_columns.end)
            && !self.has_uniform_left_border(&left_rows, gutter_columns.start)
    }

    /// Reports whether the cells of `row_indices` from `gutter_end` onward contain one token, the same in each row.
    fn has_uniform_right_border(&mut self, row_indices: &[usize], gutter_end: usize) -> bool {
        let first_cell = self.cell(row_indices[0], gutter_end..MASK_COLUMNS);
        !first_cell.contains(' ')
            && row_indices[1..].iter().all(|&row_index| self.cell(row_index, gutter_end..MASK_COLUMNS) == first_cell)
    }

    /// Reports whether the cells of `row_indices` from each head to `gutter_start` contain the same single token.
    fn has_uniform_left_border(&mut self, row_indices: &[usize], gutter_start: usize) -> bool {
        let head_columns: Vec<usize> = row_indices
            .iter()
            .map(|&row_index| self.scans[row_index].as_ref().map_or(0, |scan| scan.head_end_column))
            .collect();
        let first_cell = self.cell(row_indices[0], head_columns[0]..gutter_start);
        !first_cell.contains(' ')
            && row_indices[1..]
                .iter()
                .zip(&head_columns[1..])
                .all(|(&row_index, &head_column)| self.cell(row_index, head_column..gutter_start) == first_cell)
    }
}

/// Returns the rows of each table of Markdown with two columns or more.
/// Its cells need no alignment, so the projection can miss its rows.
/// The delimiter row, such as `|---|---|`, scores as code by its look.
pub(super) fn markdown_table_ranges(scans: &[Option<RowScan>], texts: &[&str]) -> Vec<Range<usize>> {
    let is_row = |row_index: usize| scans[row_index].is_some() && texts[row_index].contains('|');
    (1..scans.len())
        .filter(|&delimiter_index| {
            is_row(delimiter_index - 1)
                && is_row(delimiter_index)
                && delimiter_row_column_count(texts[delimiter_index])
                    == Some(markdown_cells(texts[delimiter_index - 1]).len())
        })
        .map(|delimiter_index| {
            let table_end =
                (delimiter_index + 1..scans.len()).find(|&row_index| !is_row(row_index)).unwrap_or(scans.len());
            delimiter_index - 1..table_end
        })
        .collect()
}

/// Returns the count of the cells of `row` if it is a delimiter row of a table of Markdown with two columns or more.
/// Each cell of such a row contains only hyphens, with an optional colon at each end.
/// A table of one column has the look of a box in a diagram, so its delimiter row does not count.
pub(super) fn delimiter_row_column_count(row: &str) -> Option<usize> {
    let cells = markdown_cells(row);
    let is_delimiter_row = cells.iter().all(|cell| {
        let cell = cell.trim();
        let text_after_left_colon = cell.strip_prefix(':').unwrap_or(cell);
        let hyphens = text_after_left_colon.strip_suffix(':').unwrap_or(text_after_left_colon);
        !hyphens.is_empty() && hyphens.bytes().all(|byte| byte == b'-')
    });
    (is_delimiter_row && cells.len() >= 2).then_some(cells.len())
}

/// Returns the cells of `row`, a row of a table of Markdown.
/// A `|` at each end of the row is optional, and `\|` is text of a cell.
fn markdown_cells(row: &str) -> Vec<&str> {
    let row = row.trim();
    let row = row.strip_prefix('|').unwrap_or(row);
    let mut cells = Vec::new();
    let mut cell_start = 0;
    for (separator_start, _) in row.match_indices('|') {
        if !row[..separator_start].ends_with('\\') {
            cells.push(&row[cell_start..separator_start]);
            cell_start = separator_start + 1;
        }
    }
    if cell_start < row.len() {
        cells.push(&row[cell_start..]);
    }
    cells
}

/// Returns, for each row, whether the projection places it in a table.
/// `scans` contains the scan of each row that the judgment reads.
/// It contains `None` for a row that ends a window, such as a blank row or a directive.
pub(super) fn classify_rows_by_projection(scans: &[Option<RowScan>], texts: &[&str]) -> Vec<bool> {
    let mut is_table_row = vec![false; scans.len()];
    // A gutter needs two rows with text to its right after 2 blanks.
    // Those blanks are an indent or a gap inside the text.
    let candidate_count = scans
        .iter()
        .flatten()
        .filter(|scan| scan.has_inner_gap || scan.ink != [0; MASK_WORDS] && first_ink_column(scan) >= 2)
        .count();
    if candidate_count < 2 {
        return is_table_row;
    }
    let mut grid = RowGrid { scans, texts, columns: vec![None; scans.len()] };
    // A row can share a gutter with only the last rows of an earlier window, so each row starts a window of its own.
    for start in 0..scans.len() {
        let Some(first_scan) = &scans[start] else {
            continue;
        };
        let mut window = RowWindow::new();
        window.push_row(first_scan);
        let mut end = start;
        while let Some(Some(next_scan)) = scans.get(end + 1) {
            let mut extended_window = window.clone();
            extended_window.push_row(next_scan);
            if !(grid.has_gutter(start..=end + 1, &extended_window, GutterTolerance::Strict)
                || grid.has_gutter(start..=end + 1, &extended_window, GutterTolerance::Tolerant))
            {
                break;
            }
            window = extended_window;
            end += 1;
        }
        if end > start {
            for is_marked in &mut is_table_row[start..=end] {
                *is_marked = true;
            }
        }
    }
    is_table_row
}

fn first_ink_column(scan: &RowScan) -> usize {
    next_column_with_bit(&scan.ink, 0, ColumnBit::Set)
}
