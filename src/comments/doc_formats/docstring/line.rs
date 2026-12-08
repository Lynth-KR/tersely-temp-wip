// SPDX-License-Identifier: MIT
//! The napoleon port and the docutils port share the line type of this module.

/// This struct is a line of the text that docutils reads, with the place that its bytes come from.
/// Napoleon builds text from rows of the docstring and from text of its own.
/// So a line can start with generated text.
#[derive(Clone, Debug, Default)]
pub(super) struct Line {
    pub(super) text: String,
    /// The index of the row that holds `text[synth..]`, or `None` when no row holds any of the line.
    pub(super) row: Option<usize>,
    /// The bytes of `text` before this index have no place in the row, because napoleon generated them.
    pub(super) synth: usize,
    /// The byte of the row where `text[synth..]` begins.
    pub(super) src: usize,
    /// These are the lines that follow this one inside the same element of napoleon.
    /// Napoleon joins the lines of the description of a `Raises` entry with newlines into one element.
    /// So the indent and the dedent of a caller touch the first line only.
    pub(super) rest: Vec<Line>,
}

impl Line {
    /// Creates the line of a row, without the whitespace at its end, as `string2lines` of docutils reads it.
    pub(super) fn source(row: usize, text: &str) -> Self {
        Self { text: text.trim_end().to_string(), row: Some(row), synth: 0, src: 0, rest: Vec::new() }
    }

    /// Creates a line that no row holds.
    pub(super) fn generated(text: impl Into<String>) -> Self {
        Self { text: text.into(), row: None, synth: 0, src: 0, rest: Vec::new() }
    }

    /// Reports whether the line holds only whitespace.
    pub(super) fn blank(&self) -> bool {
        self.text.trim().is_empty()
    }

    /// Returns the line without its first `count` bytes.
    pub(super) fn skip(&self, count: usize) -> Self {
        let count = self.text.floor_char_boundary(count.min(self.text.len()));
        let (synth, src) =
            if count <= self.synth { (self.synth - count, self.src) } else { (0, self.src + count - self.synth) };
        Self { text: self.text[count..].to_string(), row: self.row, synth, src, rest: self.rest.clone() }
    }

    /// Returns the line without its first `chars` characters.
    pub(super) fn skip_chars(&self, chars: usize) -> Self {
        self.skip(self.text.char_indices().nth(chars).map_or(self.text.len(), |(at, _)| at))
    }

    /// Returns the line with generated `prefix` before its text.
    pub(super) fn prefixed(&self, prefix: &str) -> Self {
        Self {
            text: format!("{prefix}{}", self.text),
            row: self.row,
            synth: self.synth + prefix.len(),
            src: self.src,
            rest: self.rest.clone(),
        }
    }

    /// Returns the line without the whitespace at its start and at its end.
    pub(super) fn trimmed(&self) -> Self {
        let lead = self.text.len() - self.text.trim_start().len();
        let mut line = self.skip(lead);
        line.text.truncate(line.text.trim_end().len());
        line
    }

    /// Returns the byte of the row where the text at byte `at` of the line comes from.
    /// A byte of generated text gives the start of the text that follows it.
    pub(super) fn place(&self, at: usize) -> usize {
        self.src + at.saturating_sub(self.synth)
    }

    /// Returns the byte of the row where the text of the row begins in this line.
    pub(super) fn first_place(&self) -> usize {
        self.src
    }
}

/// Splits the elements of napoleon into the lines that docutils reads.
pub(super) fn flatten(lines: Vec<Line>) -> Vec<Line> {
    let mut out = Vec::with_capacity(lines.len());
    for mut line in lines {
        let rest = std::mem::take(&mut line.rest);
        out.push(line);
        out.extend(flatten(rest));
    }
    out
}

/// Returns the number of whitespace characters at the start of `text`, as `str.isspace` of Python counts them.
pub(super) fn indent_chars(text: &str) -> usize {
    text.chars().take_while(|&ch| is_space(ch)).count()
}

/// Reports whether Python `str.isspace` is true for `ch`.
pub(super) fn is_space(ch: char) -> bool {
    ch.is_whitespace() || matches!(ch, '\u{1c}'..='\u{1f}')
}

/// Expands the tabs of `text` to the next multiple of 8 columns, as `str.expandtabs` does.
/// It returns the byte of the new text that each byte of `text` becomes, so that a caller can move places.
pub(super) fn expand_tabs(text: &str, columns: &[Option<u32>]) -> Option<(String, Vec<Option<u32>>)> {
    if !text.contains('\t') {
        return None;
    }
    let mut out = String::with_capacity(text.len() + 8);
    let mut places = Vec::with_capacity(columns.len() + 8);
    let mut column = 0usize;
    for (at, ch) in text.char_indices() {
        let place = columns.get(at).copied().flatten();
        if ch == '\t' {
            let fill = 8 - column % 8;
            out.extend(std::iter::repeat_n(' ', fill));
            places.extend(std::iter::repeat_n(place, fill));
            column += fill;
        } else {
            out.push(ch);
            places.extend(std::iter::repeat_n(place, ch.len_utf8()));
            column += 1;
        }
    }
    Some((out, places))
}
