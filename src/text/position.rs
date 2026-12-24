// SPDX-License-Identifier: MIT
//! This module defines position types in a text and converts between byte offsets and character columns.
//!
//! Rust checks a type at compile time, and it never checks a name.
//! A value receives its type where it originates.
//! The code unwraps it with `get` only for an operation that needs the raw number, such as indexing a list.

use std::cmp::Ordering;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::marker::PhantomData;
use std::num::NonZeroU32;
use std::ops::{Add, AddAssign, Range, Sub, SubAssign};

/// Returns `value` in 32 bits, or `u32::MAX` for a value that 32 bits cannot store.
fn narrow(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

/// Returns `value` as a `usize`, which stores each `u32` on the targets that Tersely builds for.
fn widen(value: u32) -> usize {
    usize::try_from(value).unwrap_or(usize::MAX)
}

/// This is the number of a line of a text, which counts from 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct LineNumber(NonZeroU32);

impl LineNumber {
    pub(crate) const FIRST: Self = Self(NonZeroU32::MIN);

    /// Returns the line number `number`, which counts from 1.
    /// A `number` of 0 is a defect of the caller, so a debug build panics, and a release build returns the first line.
    #[must_use]
    pub(crate) fn new(number: usize) -> Self {
        debug_assert!(number > 0, "a line number counts from 1");
        Self::of_index(number.saturating_sub(1))
    }

    /// Returns the number of the line whose index from 0 is `index`, as `enumerate` and tree-sitter count it.
    #[must_use]
    pub(crate) fn of_index(index: usize) -> Self {
        Self(NonZeroU32::MIN.saturating_add(narrow(index)))
    }

    /// Returns the number, which counts from 1.
    #[must_use]
    pub(crate) fn get(self) -> usize {
        widen(self.0.get())
    }

    /// Returns the index of the line from 0, for a list of the lines of a text.
    #[must_use]
    pub(crate) fn index(self) -> usize {
        self.get() - 1
    }

    /// Returns the line number before this one, or `None` for the first line.
    #[must_use]
    pub(crate) fn previous(self) -> Option<Self> {
        NonZeroU32::new(self.0.get() - 1).map(Self)
    }

    #[must_use]
    pub(crate) fn next(self) -> Self {
        Self(self.0.saturating_add(1))
    }

    #[must_use]
    pub(crate) fn advance(self, lines: usize) -> Self {
        Self(self.0.saturating_add(narrow(lines)))
    }
}

impl From<NonZeroU32> for LineNumber {
    fn from(number: NonZeroU32) -> Self {
        Self(number)
    }
}

impl fmt::Display for LineNumber {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

/// This is a count of characters, such as the characters of a line before a column or the length of a finding.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct CharCount(u32);

impl CharCount {
    pub(crate) const MAX: Self = Self(u32::MAX);

    /// Returns the count `count`, or `u32::MAX` for a count that 32 bits cannot store.
    #[must_use]
    pub(crate) fn new(count: usize) -> Self {
        Self(narrow(count))
    }

    #[must_use]
    pub(crate) fn of(text: &str) -> Self {
        Self::new(text.chars().count())
    }

    #[must_use]
    pub(crate) fn get(self) -> usize {
        widen(self.0)
    }
}

impl Add for CharCount {
    type Output = Self;

    fn add(self, other: Self) -> Self {
        Self(self.0.saturating_add(other.0))
    }
}

/// This is a column of a line in characters, which counts from 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct CharColumn(NonZeroU32);

impl CharColumn {
    pub(crate) const FIRST: Self = Self(NonZeroU32::MIN);

    /// Returns the column `column`, which counts from 1, as a test writes it.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn new(column: usize) -> Self {
        debug_assert!(column > 0, "a column counts from 1");
        Self::after(CharCount::new(column.saturating_sub(1)))
    }

    /// Returns the column of the character that follows `chars_before` characters of its line.
    #[must_use]
    pub(crate) fn after(chars_before: CharCount) -> Self {
        Self(NonZeroU32::MIN.saturating_add(chars_before.0))
    }

    #[must_use]
    pub(crate) fn chars_before(self) -> CharCount {
        CharCount(self.0.get() - 1)
    }

    /// Returns the column, which counts from 1.
    #[must_use]
    pub(crate) fn get(self) -> usize {
        widen(self.0.get())
    }
}

impl Add<CharCount> for CharColumn {
    type Output = Self;

    fn add(self, count: CharCount) -> Self {
        Self(self.0.saturating_add(count.0))
    }
}

impl AddAssign<CharCount> for CharColumn {
    fn add_assign(&mut self, count: CharCount) {
        *self = *self + count;
    }
}

impl fmt::Display for CharColumn {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

/// This is a 0-based byte offset within a single line of text.
/// A unit stores an `Option<Place>` for each byte of its text, and 32 bits limit that value to 8 bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct ByteInLine(u32);

impl ByteInLine {
    pub(crate) const ZERO: Self = Self(0);

    /// Returns the byte offset `offset` within a line, or `u32::MAX` for an offset that 32 bits cannot store.
    #[must_use]
    pub(crate) fn new(offset: usize) -> Self {
        Self(narrow(offset))
    }

    #[must_use]
    pub(crate) fn get(self) -> usize {
        widen(self.0)
    }
}

impl Add<usize> for ByteInLine {
    type Output = Self;

    fn add(self, bytes: usize) -> Self {
        Self(self.0.saturating_add(narrow(bytes)))
    }
}

impl AddAssign<usize> for ByteInLine {
    fn add_assign(&mut self, bytes: usize) {
        *self = *self + bytes;
    }
}

impl Sub for ByteInLine {
    type Output = usize;

    fn sub(self, other: Self) -> usize {
        self.get().saturating_sub(other.get())
    }
}

impl fmt::Display for ByteInLine {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

/// This marker type names the full text of a source file for `ByteOffset<SourceFile>`.
pub(crate) struct SourceFile;

/// This is a 0-based byte offset in the text named by the marker type `T`.
pub(crate) struct ByteOffset<T>(usize, PhantomData<fn() -> T>);

impl<T> ByteOffset<T> {
    pub(crate) const ZERO: Self = Self(0, PhantomData);

    #[must_use]
    pub(crate) const fn new(offset: usize) -> Self {
        Self(offset, PhantomData)
    }

    #[must_use]
    pub(crate) const fn get(self) -> usize {
        self.0
    }
}

impl<T> Clone for ByteOffset<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for ByteOffset<T> {}

impl<T> Default for ByteOffset<T> {
    fn default() -> Self {
        Self::ZERO
    }
}

impl<T> fmt::Debug for ByteOffset<T> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_tuple("ByteOffset").field(&self.0).finish()
    }
}

impl<T> fmt::Display for ByteOffset<T> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

impl<T> PartialEq for ByteOffset<T> {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}

impl<T> Eq for ByteOffset<T> {}

impl<T> PartialOrd for ByteOffset<T> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl<T> Ord for ByteOffset<T> {
    fn cmp(&self, other: &Self) -> Ordering {
        self.0.cmp(&other.0)
    }
}

impl<T> Hash for ByteOffset<T> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.0.hash(state);
    }
}

impl<T> Add<usize> for ByteOffset<T> {
    type Output = Self;

    fn add(self, bytes: usize) -> Self {
        Self(self.0.saturating_add(bytes), PhantomData)
    }
}

impl<T> AddAssign<usize> for ByteOffset<T> {
    fn add_assign(&mut self, bytes: usize) {
        self.0 = self.0.saturating_add(bytes);
    }
}

impl<T> Sub for ByteOffset<T> {
    type Output = usize;

    fn sub(self, other: Self) -> usize {
        self.0.saturating_sub(other.0)
    }
}

impl<T> SubAssign<usize> for ByteOffset<T> {
    fn sub_assign(&mut self, bytes: usize) {
        self.0 = self.0.saturating_sub(bytes);
    }
}

/// Returns the raw byte range of `range` for slicing the text that `T` names.
#[must_use]
pub(crate) fn raw_byte_range<T>(range: &Range<ByteOffset<T>>) -> Range<usize> {
    range.start.get()..range.end.get()
}

/// Returns the column of the byte `offset` in `line`.
/// A finding reports this column.
/// An offset past the end of `line` adds one column for each byte past it.
#[must_use]
pub(crate) fn char_column(line: &str, offset: usize) -> CharColumn {
    let char_boundary = line.floor_char_boundary(offset);
    let chars_before = line[..char_boundary].chars().count();
    let bytes_past_end = offset.saturating_sub(line.len());
    CharColumn::after(CharCount::new(chars_before + bytes_past_end))
}

/// Returns the byte range in `line` of the `length` characters from `column`.
/// If `column` is past the last character of `line` or the range ends past the end of `line`, it returns `None`.
#[must_use]
pub(crate) fn byte_range_of_chars(line: &str, column: CharColumn, length: CharCount) -> Option<Range<ByteInLine>> {
    let char_starts: Vec<usize> = line.char_indices().map(|(byte, _)| byte).collect();
    let start_index = column.chars_before().get();
    let end_index = start_index.checked_add(length.get())?;
    let start = *char_starts.get(start_index)?;
    let end = if end_index == char_starts.len() { line.len() } else { *char_starts.get(end_index)? };
    Some(ByteInLine::new(start)..ByteInLine::new(end))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_number_counts_from_one_and_its_index_from_zero() {
        assert_eq!(LineNumber::of_index(0), LineNumber::new(1));
        assert_eq!(LineNumber::of_index(4).get(), 5);
        assert_eq!(LineNumber::of_index(4).index(), 4);
        assert_eq!(LineNumber::of_index(4).to_string(), "5");
    }

    #[test]
    fn a_column_follows_the_characters_before_it() {
        assert_eq!(CharColumn::after(CharCount::of("café ")), CharColumn::new(6));
        assert_eq!(CharColumn::after(CharCount::default()), CharColumn::FIRST);
        assert_eq!(CharColumn::new(6).chars_before(), CharCount::new(5));
    }

    #[test]
    fn a_number_past_32_bits_saturates() {
        assert_eq!(LineNumber::of_index(usize::MAX).get(), widen(u32::MAX));
        assert_eq!(CharCount::new(usize::MAX).get(), widen(u32::MAX));
    }

    #[test]
    fn char_column_counts_the_characters_before_a_byte_offset() {
        assert_eq!(char_column("a\u{e9}\u{20ac}b", 0), CharColumn::new(1));
        assert_eq!(char_column("a\u{e9}\u{20ac}b", 3), CharColumn::new(3));
        assert_eq!(char_column("a\u{e9}\u{20ac}b", 6), CharColumn::new(4));
        assert_eq!(char_column("a\u{e9}\u{20ac}b", 7), CharColumn::new(5));
        assert_eq!(char_column("a\u{e9}\u{20ac}b", 9), CharColumn::new(7));
    }

    #[test]
    fn byte_range_of_chars_maps_characters_and_rejects_a_range_outside_the_line() {
        assert_eq!(
            byte_range_of_chars("aé b", CharColumn::new(2), CharCount::new(2)),
            Some(ByteInLine::new(1)..ByteInLine::new(4))
        );
        assert_eq!(
            byte_range_of_chars("aé b", CharColumn::new(1), CharCount::new(4)),
            Some(ByteInLine::new(0)..ByteInLine::new(5))
        );
        assert_eq!(
            byte_range_of_chars("aé b", CharColumn::new(4), CharCount::new(1)),
            Some(ByteInLine::new(4)..ByteInLine::new(5))
        );
        assert_eq!(
            byte_range_of_chars("aé b", CharColumn::new(2), CharCount::new(0)),
            Some(ByteInLine::new(1)..ByteInLine::new(1))
        );
        assert_eq!(byte_range_of_chars("aé b", CharColumn::new(4), CharCount::new(2)), None);
        assert_eq!(byte_range_of_chars("aé b", CharColumn::new(5), CharCount::new(0)), None);
        assert_eq!(byte_range_of_chars("", CharColumn::new(1), CharCount::new(0)), None);
        assert_eq!(byte_range_of_chars("ab", CharColumn::new(usize::MAX), CharCount::new(2)), None);
    }

    #[test]
    fn line_number_steps_forward() {
        assert_eq!(LineNumber::FIRST.next(), LineNumber::new(2));
        assert_eq!(LineNumber::new(3).advance(4), LineNumber::new(7));
    }

    #[test]
    fn byte_in_line_and_byte_offset_track_offsets_and_distances() {
        let start = ByteInLine::new(4);
        let end = start + 6;
        assert_eq!(end.get(), 10);
        assert_eq!(end - start, 6);

        let file_start = ByteOffset::<SourceFile>::ZERO + 12;
        let file_end = file_start + 8;
        assert_eq!(file_end.get(), 20);
        assert_eq!(file_end - file_start, 8);
    }

    #[test]
    fn byte_offset_subtracts_a_length_and_stops_at_zero() {
        let mut offset = ByteOffset::<SourceFile>::new(5);
        offset -= 2;
        assert_eq!(offset.get(), 3);
        offset -= 7;
        assert_eq!(offset, ByteOffset::ZERO);
    }

    #[test]
    fn raw_byte_range_returns_the_bounds_for_slicing() {
        let range = ByteOffset::<SourceFile>::new(2)..ByteOffset::new(5);
        assert_eq!(raw_byte_range(&range), 2..5);
        assert_eq!(&"abcdefg"[raw_byte_range(&range)], "cde");
    }
}
