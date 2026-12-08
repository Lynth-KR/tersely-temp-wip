// SPDX-License-Identifier: MIT
//! This module shares the scanning of inline code and the line edits that keep source columns.

use std::borrow::Cow;

use fancy_regex::{Captures as FancyCaptures, Regex as FancyRegex};
use regex::{Captures as PlainCaptures, Regex as PlainRegex};

use crate::comments::doc_formats::{Edited, Role, Row};
use crate::text::span_ranges;

/// An edit builds a line from slices of existing text and new text while tracking source columns.
/// The edit copies the line only when the first change comes.
pub(crate) struct Edit<'a> {
    text: &'a str,
    columns: &'a [Option<u32>],
    out: String,
    kept: Vec<Option<u32>>,
    at: usize,
    copied: bool,
}

impl<'a> Edit<'a> {
    /// Starts an edit pass over `text` and its `columns`, which hold one place for each byte of `text`.
    pub(crate) fn new(text: &'a str, columns: &'a [Option<u32>]) -> Self {
        Self { text, columns, out: String::new(), kept: Vec::new(), at: 0, copied: false }
    }

    /// Copies the text and columns before the cursor, which the edit has kept so far, when the first change comes.
    fn copy_kept(&mut self) {
        if !self.copied {
            self.out.reserve(self.text.len());
            self.out.push_str(&self.text[..self.at]);
            self.kept.reserve(self.columns.len());
            self.kept.extend_from_slice(&self.columns[..self.at]);
            self.copied = true;
        }
    }

    /// Copies text and columns from the cursor up to UTF-8 byte index `end`.
    pub(crate) fn keep(&mut self, end: usize) {
        if end > self.at {
            if self.copied {
                self.out.push_str(&self.text[self.at..end]);
                self.kept.extend_from_slice(&self.columns[self.at..end]);
            }
            self.at = end;
        }
    }

    /// Discards source text from the cursor up to UTF-8 byte index `end`.
    pub(crate) fn drop(&mut self, end: usize) {
        if end > self.at {
            self.copy_kept();
            self.at = end;
        }
    }

    /// Appends replacement `text` and assigns `column` to each appended byte.
    pub(crate) fn put(&mut self, text: &str, column: Option<u32>) {
        if text.is_empty() {
            return;
        }
        self.copy_kept();
        self.out.push_str(text);
        self.kept.resize(self.kept.len() + text.len(), column);
    }

    /// Returns the UTF-8 byte index of the cursor.
    pub(crate) fn cursor(&self) -> usize {
        self.at
    }

    /// Replaces the character at UTF-8 byte index `at`, which must not lie before the cursor, with `new`.
    /// The new text takes the column of the replaced character.
    pub(crate) fn swap(&mut self, at: usize, new: &str) {
        self.keep(at);
        let len = self.text[at..].chars().next().map_or(0, char::len_utf8);
        self.put(new, self.columns[at]);
        self.drop(at + len);
    }

    /// Replaces bytes up to `until` with `[start..end]` wrapped in backticks.
    pub(crate) fn code(&mut self, start: usize, end: usize, until: usize) {
        self.drop(start);
        let raw_inner = &self.text[start..end];
        let trimmed_start = raw_inner.trim_start();
        let lead_bytes = raw_inner.len() - trimmed_start.len();
        let trimmed = trimmed_start.trim_end();
        if !trimmed.is_empty() {
            let from = start + lead_bytes;
            self.put("`", self.columns[start]);
            // An inner backtick closes the new span early, so it becomes an apostrophe.
            self.out.extend(trimmed.chars().map(|ch| if ch == '`' { '\'' } else { ch }));
            self.kept.extend_from_slice(&self.columns[from..from + trimmed.len()]);
            self.put("`", self.columns[end - 1]);
        }
        self.drop(until);
    }

    /// Copies remaining source text and returns the edited line and columns, or `None` when nothing changed.
    pub(crate) fn done(mut self) -> Option<Edited> {
        if !self.copied {
            return None;
        }
        self.keep(self.text.len());
        Some((self.out, self.kept))
    }
}

/// Replaces the first and the last character of each match range with a backtick.
pub(crate) fn backtick_ends(
    text: &str,
    columns: &[Option<u32>],
    matches: impl IntoIterator<Item = (usize, usize)>,
) -> Option<Edited> {
    let mut edit = Edit::new(text, columns);
    for (start, end) in matches {
        edit.swap(start, "`");
        edit.swap(end - 1, "`");
    }
    edit.done()
}

/// Reports whether byte index `at` lies inside one of the `(start, end)` byte ranges in `spans`.
/// The ranges must stay in order and apart, as those of `span_ranges` do.
pub(crate) fn in_span(spans: &[(usize, usize)], at: usize) -> bool {
    let next = spans.partition_point(|&(_, end)| end <= at);
    spans.get(next).is_some_and(|&(start, _)| start <= at)
}

/// Keeps the items of `found` whose match, at the byte index that `start` returns, lies outside the backtick `spans`.
fn outside<C>(found: impl Iterator<Item = C>, spans: &[(usize, usize)], start: impl Fn(&C) -> usize) -> Vec<C> {
    found.filter(|item| !in_span(spans, start(item))).collect()
}

/// Returns `FancyRegex` captures whose match starts outside the backtick `spans`.
pub(crate) fn outside_spans<'t>(
    text: &'t str,
    spans: &[(usize, usize)],
    pattern: &FancyRegex,
) -> Vec<FancyCaptures<'t, str>> {
    outside(pattern.captures_iter(text).filter_map(Result::ok), spans, |caps| caps.get(0).map_or(0, |m| m.start()))
}

/// Returns plain `Regex` captures whose match starts outside the backtick `spans`.
pub(crate) fn outside_spans_plain<'t>(
    text: &'t str,
    spans: &[(usize, usize)],
    pattern: &PlainRegex,
) -> Vec<PlainCaptures<'t>> {
    outside(pattern.captures_iter(text), spans, |caps| caps.get(0).map_or(0, |m| m.start()))
}

/// The passes of a cleaning edit a `Line` one after another.
/// The line stays borrowed until a pass changes it, and its backtick spans stay until then too.
pub(crate) struct Line<'a> {
    text: Cow<'a, str>,
    columns: Cow<'a, [Option<u32>]>,
    spans: Option<Vec<(usize, usize)>>,
}

impl<'a> Line<'a> {
    /// Starts a cleaning of `text` and its `columns`, which hold one place for each byte of `text`.
    pub(crate) fn new(text: &'a str, columns: &'a [Option<u32>]) -> Self {
        Self { text: Cow::Borrowed(text), columns: Cow::Borrowed(columns), spans: None }
    }

    /// Runs `pass` on the line with the byte ranges of its backtick spans.
    /// A pass returns the edited line, or `None` when it changes nothing.
    pub(crate) fn pass<F>(&mut self, pass: F)
    where
        F: FnOnce(&str, &[Option<u32>], &[(usize, usize)]) -> Option<Edited>,
    {
        let spans = self.spans.get_or_insert_with(|| span_ranges(&self.text));
        if let Some((text, columns)) = pass(&self.text, &self.columns, spans) {
            self.text = Cow::Owned(text);
            self.columns = Cow::Owned(columns);
            self.spans = None;
        }
    }

    /// Returns the line and its columns when a pass changed them, and `None` otherwise.
    pub(crate) fn into_edited(self) -> Option<Edited> {
        match (self.text, self.columns) {
            (Cow::Owned(text), Cow::Owned(columns)) => Some((text, columns)),
            _ => None,
        }
    }
}

/// Returns the UTF-8 byte index after whitespace starting at `at`.
pub(crate) fn skip_spaces(text: &str, at: usize) -> usize {
    let rest = &text[at..];
    at + rest.len() - rest.trim_start().len()
}

/// Returns the UTF-8 byte index after whitespace and the next non-whitespace word.
pub(crate) fn skip_word(text: &str, at: usize) -> usize {
    let start = skip_spaces(text, at);
    let rest = &text[start..];
    start + rest.find(char::is_whitespace).unwrap_or(rest.len())
}

/// Returns the byte index where prose starts after `words` header words and following spaces.
pub(crate) fn head_end(text: &str, mut at: usize, words: usize) -> usize {
    for _ in 0..words {
        at = skip_word(text, at);
    }
    skip_spaces(text, at)
}

/// Trims trailing sentence punctuation and closing parentheses after the first character in `[start..end]`.
pub(crate) fn trim_stop(text: &str, start: usize, end: usize) -> usize {
    let first = text[start..end].chars().next().map_or(0, char::len_utf8);
    let rest = text[start + first..end].trim_end_matches(['.', ',', ';', ':', '!', '?', ')']);
    start + first + rest.len()
}

/// Returns the byte index of the `}` that brings `depth` to zero, scanning `text` from `start`.
pub(crate) fn close_brace(text: &str, start: usize, depth: &mut usize) -> Option<usize> {
    for (idx, ch) in text[start..].char_indices() {
        if ch == '{' {
            *depth += 1;
        } else if ch == '}' {
            *depth = depth.saturating_sub(1);
            if *depth == 0 {
                return Some(start + idx);
            }
        }
    }
    None
}

/// Decides a row that opens with a tag: prose after `words` header words, or markup when `words` is `None`.
pub(crate) fn decide_tag(row: &mut Row, end: usize, words: Option<usize>) {
    match words {
        Some(words) => {
            let start = head_end(&row.text, end, words);
            row.prose_from(start, true);
        }
        None => row.tag_markup(),
    }
}

/// A closer is a matcher that finds where an inline or multiline doc code construct ends.
#[derive(Debug)]
pub(crate) enum Closer {
    Plain(&'static PlainRegex),
    /// This variant matches a command that starts with `@` or a backslash and names `word`.
    /// A `whole` word ends where no ASCII letter follows.
    Command {
        word: &'static str,
        whole: bool,
    },
    Braces {
        depth: usize,
    },
}

impl Closer {
    /// Finds the closing `(start, end)` byte range at or after `start`, if present on this line.
    pub(crate) fn find(&mut self, text: &str, start: usize) -> Option<(usize, usize)> {
        match self {
            Closer::Plain(re) => re.find_at(text, start).map(|m| (m.start(), m.end())),
            Closer::Command { word, whole } => text[start..].match_indices(['@', '\\']).find_map(|(rel, _)| {
                let at = start + rel;
                let end = at + 1 + word.len();
                let named = text[at + 1..].starts_with(*word);
                (named && !(*whole && text[end..].starts_with(|ch: char| ch.is_ascii_alphabetic())))
                    .then_some((at, end))
            }),
            Closer::Braces { depth } => close_brace(text, start, depth).map(|at| (at, at + 1)),
        }
    }
}

/// A span is one inline or multiline code span found on a single line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Span {
    /// This variant covers the part of a construct that starts here and stays open to the end of the line.
    /// It starts at 0 when an earlier line opened the construct and this line leaves it open.
    Open { start: usize },
    /// This variant covers the end of a construct that an earlier line opened: bytes `0..end` are code.
    Carried { end: usize },
    /// This variant covers a construct that starts and ends on this line.
    /// The text between its delimiters is in `inner`.
    Closed { start: usize, end: usize, inner: (usize, usize) },
}

impl Span {
    fn start(self) -> usize {
        match self {
            Span::Open { start } | Span::Closed { start, .. } => start,
            Span::Carried { .. } => 0,
        }
    }

    /// Returns the byte index where the span ends on a line of `len` bytes.
    fn end(self, len: usize) -> usize {
        match self {
            Span::Open { .. } => len,
            Span::Carried { end } | Span::Closed { end, .. } => end,
        }
    }
}

/// This scanner keeps state to find inline and multiline code blocks across consecutive rows.
pub(crate) struct Scanner {
    opener: &'static FancyRegex,
    closer_of: fn(&FancyCaptures<'_, str>) -> Option<Closer>,
    closer: Option<Closer>,
}

impl Scanner {
    /// Creates a scanner that starts code blocks on `opener` and closes them via `closer_of`.
    pub(crate) fn new(opener: &'static FancyRegex, closer_of: fn(&FancyCaptures<'_, str>) -> Option<Closer>) -> Self {
        Self { opener, closer_of, closer: None }
    }

    /// Reports whether an unclosed construct from a prior line remains open.
    pub(crate) fn is_open(&self) -> bool {
        self.closer.is_some()
    }

    /// Extracts code spans on one line, updating open multiline state.
    pub(crate) fn split(&mut self, text: &str) -> Vec<Span> {
        let mut spans = Vec::new();
        let mut pos = 0usize;
        let mut start = 0usize;
        let mut inner = 0usize;
        let mut carried = self.closer.is_some();
        loop {
            let active = if let Some(active) = self.closer.as_mut() {
                active
            } else {
                let Some(found) = self.opener.captures_from_pos(text, pos).ok().flatten() else {
                    return spans;
                };
                let Some(m) = found.get(0) else {
                    return spans;
                };
                let Some(closer) = (self.closer_of)(&found) else {
                    return spans;
                };
                start = m.start();
                inner = m.end();
                pos = m.end();
                carried = false;
                self.closer.insert(closer)
            };
            let closing = active.find(text, pos);
            match closing {
                None => {
                    spans.push(Span::Open { start });
                    return spans;
                }
                Some((close_start, close_end)) => {
                    spans.push(if carried {
                        Span::Carried { end: close_end }
                    } else {
                        Span::Closed { start, end: close_end, inner: (inner, close_start) }
                    });
                    self.closer = None;
                    pos = close_end;
                }
            }
        }
    }
}

/// Splits `row` into code spans with `scanner`, applies them, and reports whether the row has a role.
pub(crate) fn scan_row(scanner: &mut Scanner, row: &mut Row) -> bool {
    let spans = scanner.split(&row.text);
    apply_spans(row, &spans);
    row.role.is_some()
}

/// Marks a row as code when no text sits outside `spans`, or rewrites inline code spans.
pub(crate) fn apply_spans(row: &mut Row, spans: &[Span]) {
    if spans.is_empty() {
        return;
    }
    // The spans stay in order and apart, so the text outside them lies in the gaps between them.
    let mut covered = 0usize;
    let mut all_code_or_space = true;
    for span in spans {
        all_code_or_space &= row.text.get(covered..span.start()).is_none_or(|gap| gap.trim().is_empty());
        covered = covered.max(span.end(row.text.len()));
    }
    all_code_or_space &= row.text[covered..].trim().is_empty();
    if all_code_or_space {
        row.role = Some(Role::Code);
        return;
    }
    let mut edit = Edit::new(&row.text, &row.columns);
    for span in spans {
        edit.keep(span.start());
        match *span {
            Span::Closed { end, inner: (inner_start, inner_end), .. } => edit.code(inner_start, inner_end, end),
            _ => edit.drop(span.end(row.text.len())),
        }
    }
    if let Some((text, columns)) = edit.done() {
        row.text = text;
        row.columns = columns;
    }
    if spans[0].start() == 0 {
        let lead = row.indent();
        row.trim_leading(lead);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::places_of;

    #[test]
    fn edit_code_tracks_unicode_columns() -> Result<(), Box<dyn std::error::Error>> {
        let text = "See \u{03b1} \\c  \u{03b2}\u{03b3}. end";
        let cols = places_of(text, 0);
        let mut edit = Edit::new(text, &cols);
        let cmd_start = text.find("\\c").ok_or("missing \\c")?;
        let word_start = cmd_start + 4;
        let word_end = trim_stop(text, word_start, skip_word(text, word_start));
        edit.keep(cmd_start);
        edit.drop(word_start);
        edit.code(word_start, word_end, word_end);
        let (out, out_cols) = edit.done().unwrap_or_default();
        assert_eq!(out, "See \u{03b1} `\u{03b2}\u{03b3}`. end");
        assert_eq!(out_cols.len(), out.len());
        assert_eq!(out_cols, [0, 1, 2, 3, 4, 4, 6, 11, 11, 11, 13, 13, 13, 15, 16, 17, 18, 19].map(Some));
        Ok(())
    }

    #[test]
    fn head_end_and_trim_stop_handle_multibyte_chars() {
        let text = "@param \u{03b1}\u{03b2}   The value.";
        let after_tag = "@param".len();
        let start = head_end(text, after_tag, 1);
        assert_eq!(&text[start..], "The value.");
        assert_eq!(trim_stop("\u{03b1}.", 0, "\u{03b1}.".len()), "\u{03b1}".len());
        assert_eq!(trim_stop(".", 0, 1), 1);
        assert_eq!(trim_stop("..", 0, 2), 1);
        assert_eq!(trim_stop("a.).x", 0, 4), 1);
        assert_eq!(trim_stop("a.).x", 0, 5), 5);
    }

    #[test]
    fn an_edit_that_changes_nothing_gives_no_copy() {
        let text = "See \u{03b1} [x] end.";
        let cols = places_of(text, 0);
        let mut edit = Edit::new(text, &cols);
        edit.keep(5);
        edit.drop(5);
        edit.put("", None);
        edit.keep(text.len());
        assert_eq!(edit.done(), None);
        assert_eq!(backtick_ends(text, &cols, []), None);
    }

    #[test]
    fn a_row_is_code_when_only_space_sits_between_its_spans() {
        let span = |start, end| Span::Closed { start, end, inner: (start + 1, end - 1) };
        let mut row = Row::new(1, "`a`  `b`".to_string(), places_of("`a`  `b`", 0), "///");
        apply_spans(&mut row, &[span(0, 3), span(5, 8)]);
        assert_eq!(row.role, Some(Role::Code));

        let mut row = Row::new(1, "`a` and `b`".to_string(), places_of("`a` and `b`", 0), "///");
        apply_spans(&mut row, &[span(0, 3), span(8, 11)]);
        assert_eq!(row.role, None);

        let mut row = Row::new(1, "`a` end".to_string(), places_of("`a` end", 0), "///");
        apply_spans(&mut row, &[span(0, 3)]);
        assert_eq!(row.role, None);
    }

    #[test]
    fn in_span_finds_the_range_that_holds_a_byte() {
        let spans = [(2, 5), (7, 8), (10, 14)];
        let inside: Vec<usize> = (0..16).filter(|&at| in_span(&spans, at)).collect();
        assert_eq!(inside, [2, 3, 4, 7, 10, 11, 12, 13]);
        assert!(!in_span(&[], 0));
    }
}
