// SPDX-License-Identifier: MIT
//! This module is the reader of Python docstrings.
//!
//! It reports the kind of each byte of the text of a docstring.
//! It receives the text of a string between its quotation marks.
//! It removes the margin as `prepare_docstring` of Sphinx 9.2.0 does.
//! It reads the `#:` comments of autodoc, and it chooses the style of the docstring.
//! Then it passes the lines to the reader of reStructuredText (`rst`), or to `griffe` for mkdocstrings styles.
//! Napoleon reads the sections of the Google and the NumPy style before the lines reach the machine.
//!
//! The text below, from `docstring/README.md`, states the places of prose that it accepts and how it reads them.
#![doc = include_str!("docstring/README.md")]

mod griffe;
mod napoleon;

use std::collections::BTreeMap;

use crate::parse::extract::{Comment, DocstringKind, ValueChar, docstring_value};
use crate::parse::ir::blocks::ReaderOutput;
use crate::parse::ir::map::Place;
use crate::parse::pytext::{self as text, Cell, Line, Tab, is_space};
use crate::parse::rst::roles::DefaultRole;
use crate::parse::rst::statemachine::StringList;
use crate::parse::rst::states::{FieldMode, Memo, MetadataMode};
use crate::parse::rst::{self, run_document};
use crate::text::position::ByteInLine;

/// This enum is the style of the docstrings of a project, which the setting `[doc-formats] python` specifies.
/// `Google` and `Numpy` add the sections of napoleon to the grammar of reStructuredText, and `Sphinx` adds none.
/// The styles of mkdocstrings read Markdown, with the sections of Griffe.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Style {
    #[default]
    Google,
    Numpy,
    Sphinx,
    MkdocstringsGoogle,
    MkdocstringsNumpy,
    MkdocstringsSphinx,
}

impl Style {
    /// These are the values of `[doc-formats] python`, one for each style in the order of the variants.
    pub(crate) const NAMES: [&'static str; 6] =
        ["google", "numpy", "sphinx", "mkdocstrings-google", "mkdocstrings-numpy", "mkdocstrings-sphinx"];

    /// Returns the style that the value `name` of `[doc-formats] python` names.
    pub(crate) fn named(name: &str) -> Option<Self> {
        let styles = [
            Self::Google,
            Self::Numpy,
            Self::Sphinx,
            Self::MkdocstringsGoogle,
            Self::MkdocstringsNumpy,
            Self::MkdocstringsSphinx,
        ];
        Self::NAMES.iter().position(|known| *known == name).and_then(|index| styles.get(index).copied())
    }
}

/// Reports whether the Google style reads the label `label`, such as `Returns:`, as the header of a section.
/// napoleon compares the name without its case, and a tag of the project with such a label is an error.
pub(crate) fn google_reads(label: &str) -> bool {
    label.strip_suffix(':').is_some_and(|name| napoleon::is_section(&name.to_lowercase()))
}

/// Reports whether Griffe reads the label `label`, such as `Returns:`, as the header of a section of the Google style.
/// Griffe compares the name without its case (`_section_kind` of `google.py`, Griffe 2.4.1).
pub(crate) fn griffe_google_reads(label: &str) -> bool {
    label.strip_suffix(':').is_some_and(|name| griffe::is_google_section(&name.to_lowercase()))
}

/// Returns the blocks of the Python docstring `comment`, either a quoted string or a `#:` autodoc comment.
/// `file` contains the lines of the file, which provide the column of a finding.
/// In reStructuredText styles, a docstring that nests more than 100 levels produces no block and a finding.
/// `default_role` is the role that the project declares for text in one pair of backquotes with no role.
pub(crate) fn read(comment: &Comment, style: Style, file: &[&str], default_role: Option<&str>) -> ReaderOutput {
    let lines = if comment.form.is_docstring() { docstring_lines(comment) } else { marker_lines(comment) };
    let mut memo = Memo::new(MetadataMode::Disabled);
    // The declared role of the project applies to every reStructuredText style, as `default_role` of Sphinx applies to
    // the whole project.
    // Without one, the default role of docutils, `title-reference`, produces words in the styles `sphinx` and `google`.
    // The style guide of Google says nothing about backquotes.
    // napoleon converts the docstring into reStructuredText.
    // The style guide of numpydoc instructs the author to enclose a name in single backquotes.
    // So `numpy` produces a name.
    memo.default_role = match default_role {
        Some(name) => DefaultRole::Declared(name.to_string()),
        None if style == Style::Numpy => DefaultRole::Name,
        None => DefaultRole::Words,
    };
    match style {
        Style::MkdocstringsGoogle | Style::MkdocstringsNumpy | Style::MkdocstringsSphinx => {
            return griffe::read(comment, style, file);
        }
        Style::Sphinx => run_document(&mut memo, StringList::new(lines), FieldMode::Info),
        Style::Google | Style::Numpy => {
            let dialect = if style == Style::Numpy { napoleon::Dialect::Numpy } else { napoleon::Dialect::Google };
            let mut sink = napoleon::Sink { memo: &mut memo, is_top_level: true, depth: 0 };
            // Napoleon reads the docstring of a variable separately.
            // A `#:` comment and a string after an assignment are such docstrings.
            // Napoleon also reads the docstring of a property separately.
            // The extraction marks the docstring of a property as the docstring of a variable.
            if !comment.form.is_docstring()
                || comment.form.docstring_kind().is_some_and(DocstringKind::documents_variable)
            {
                napoleon::read_attribute(&mut sink, lines, dialect);
            } else {
                napoleon::read(&mut sink, lines, dialect);
            }
        }
    }
    match memo.nesting_overflow {
        Some(opener) => rst::nesting_overflow_output(opener, file),
        // docutils links the bare URLs of its own grammar, and the reader reports them as code.
        None => ReaderOutput { links_bare_urls: true, ..memo.output },
    }
}

/// Returns the lines of the `#:` comment `comment`.
/// Sphinx strips `#:` and one space after it (`comment_re` of `sphinx/pycode/parser.py`, Sphinx 9.2.0).
/// The extraction removes the `#:` from each line.
/// This function removes the space after it.
/// It strips the whitespace at the end of the line too, as the grammar of reStructuredText does for every line.
/// `_collect_doc_comment` passes a run of `#:` lines before a variable to `dedent_docstring`, so the run loses its
/// margin as a docstring does.
/// A `#:` comment after the code of a variable is one line that Sphinx accepts unchanged.
/// A `#:` line stays one line also when it contains another line boundary as a character.
/// Examples are a form feed and `\x85`.
/// Sphinx 9.2.0 shifts the line numbers there, because `ast` and `str.splitlines` count the lines differently.
/// So Sphinx provides no reading to follow.
fn marker_lines(comment: &Comment) -> Vec<Line> {
    let mut contents = Vec::with_capacity(comment.lines.len());
    for line in &comment.lines {
        let marker_end = line.uncommented.start;
        let content_start = marker_end + usize::from(line.text_from(marker_end).starts_with(' '));
        let number = u32::try_from(line.number.get()).unwrap_or(u32::MAX);
        contents.push(
            Line::source(line.text_from(content_start), number, line.source_offset_of(content_start)).expand_tabs(),
        );
    }
    let margin = if comment.follows_code { MarginHandling::Preserve } else { MarginHandling::Dedent };
    finalize_lines(contents, &BTreeMap::new(), margin, PostDedentSplit::KeepLines)
}

/// Returns the lines of the docstring `comment`.
/// The text is the value of the string, which the extraction produces (`docstring_value`).
/// Sphinx 9.2.0 runs `prepare_docstring` (`sphinx/util/docstrings.py`) on the docstring of a module, a class or a
/// function.
/// It runs `dedent_docstring` (`sphinx/pycode/parser.py`) on a string after an assignment.
/// Both expand the tabs of the value.
/// Both strip the whitespace at the start of the first line and the margin of the later lines.
/// The reader also strips the whitespace at the end of each line.
///
/// The documentation of `inspect.cleandoc` says that it strips all leading whitespace from the first line.
/// It says too that it strips the leading whitespace that the later lines share.
/// But `cleandoc` of `CPython` 3.15.2 (`Lib/inspect.py`) strips only the space character (`lstrip(' ')`).
/// So `dedent_docstring` leaves a no-break space or a form feed in the margin of a string after an assignment.
/// The reader follows the documentation, as `prepare_docstring` does with `str.lstrip()`.
/// Every character for which `str.isspace` is true counts as whitespace.
///
/// The two functions order the split differently, and the margin depends on the order.
/// `prepare_docstring` splits the value with `str.splitlines` before it removes the margin.
/// `cleandoc` splits at `\n` only and removes the margin.
/// Then `ModuleAnalyzer.analyze` calls `splitlines` on the result (`sphinx/pycode/__init__.py`).
/// So a form feed or another boundary of `splitlines` in the value of a string after an assignment ends a line later.
/// It does so after `cleandoc` removes the margin.
/// A line after such a boundary retains the indent that it has in the source.
/// The reader splits that value at `\n` first (`value_lines` with `LineSplit::NewlineOnly`) and at the other boundaries
/// in `finalize_lines`.
/// A `#:` line has no escape, so it contains a boundary only as a character of the source.
/// The source passes `filter` of `sphinx/pycode/parser.py` first.
/// `filter` converts a form feed into a space and splits the lines of the source at the other boundaries too.
/// The reader retains each `#:` line as one line.
///
/// `filter` converts each form feed of the source into a space before Sphinx reads the file.
/// So a form feed that the source contains as a character is not a boundary in a string after an assignment.
/// The reader retains the character, because it does not rewrite the text of the author, and treats it as whitespace.
/// A form feed that an escape (`\x0c`) produces stays a boundary, because `filter` never sees it.
/// A string of any other docstring retains both kinds as boundaries, since autodoc reads its value from the module.
fn docstring_lines(comment: &Comment) -> Vec<Line> {
    let fallback_line_number =
        comment.lines.last().map_or(0, |line| u32::try_from(line.number.get()).unwrap_or(u32::MAX));
    let is_assigned = comment.form.docstring_kind() == Some(DocstringKind::Assigned);
    let line_split = if is_assigned { LineSplit::NewlineOnly } else { LineSplit::AllBoundaries };
    let post_dedent_split = if is_assigned { PostDedentSplit::SplitBoundaries } else { PostDedentSplit::KeepLines };
    let extracted = value_lines(&docstring_value(comment), fallback_line_number, line_split);
    finalize_lines(extracted.lines, &extracted.escape_ends, MarginHandling::Dedent, post_dedent_split)
}

/// Returns the lines of the docstring `comment` as Griffe 2.4.1 reads them.
/// Griffe calls `inspect.cleandoc(value.rstrip())` (`Docstring.__init__`).
/// It splits the result at `\n` (`Docstring.lines`).
/// The margin follows the documentation of `cleandoc`, as for the other styles.
/// Every character of `str.isspace` counts as whitespace.
/// `cleandoc` retains the whitespace at the end of a line, and the parser of the NumPy style reads it in a header.
pub(super) fn griffe_lines(comment: &Comment) -> Vec<Line> {
    let fallback_line_number =
        comment.lines.last().map_or(0, |line| u32::try_from(line.number.get()).unwrap_or(u32::MAX));
    let mut lines = value_lines(&docstring_value(comment), fallback_line_number, LineSplit::NewlineOnly).lines;
    // `value.rstrip()` drops the whitespace at the end of the value, line ends included.
    while lines.len() > 1 && text::is_blank(&lines[lines.len() - 1].text) {
        lines.pop();
    }
    if let Some(last) = lines.last_mut() {
        *last = last.rstrip();
    }
    let indent = |line: &Line| line.text.chars().take_while(|&ch| is_space(ch)).count();
    let margin = lines.iter().skip(1).filter(|line| !text::is_blank(&line.text)).map(indent).min();
    for (index, line) in lines.iter_mut().enumerate() {
        if index == 0 {
            *line = line.slice_from(line.text.len() - text::lstrip(&line.text).len());
        } else if let Some(margin) = margin {
            *line = line.drop_chars(margin);
        }
    }
    // `cleandoc` removes the empty lines at both ends.
    while lines.last().is_some_and(|line| line.text.is_empty()) {
        lines.pop();
    }
    let leading_empty_count = lines.iter().take_while(|line| line.text.is_empty()).count();
    lines.drain(..leading_empty_count);
    lines
}

/// This enum selects which characters end a line during initial tab expansion.
#[derive(Clone, Copy, PartialEq, Eq)]
enum LineSplit {
    /// Only `\n` ends a line, matching `str.split('\n')` in `inspect.cleandoc`.
    NewlineOnly,
    /// Every boundary of `str.splitlines` ends a line, matching `prepare_docstring`.
    AllBoundaries,
}

/// This enum selects whether `finalize_lines` strips leading whitespace from the first line and the shared margin from
/// later lines.
#[derive(Clone, Copy, PartialEq, Eq)]
enum MarginHandling {
    Dedent,
    Preserve,
}

/// This enum selects whether `finalize_lines` splits each line at remaining `str.splitlines` boundaries after margin
/// removal.
#[derive(Clone, Copy, PartialEq, Eq)]
enum PostDedentSplit {
    SplitBoundaries,
    KeepLines,
}

/// This enum records whether a line is at the end of a docstring during post-dedent boundary splitting.
#[derive(Clone, Copy, PartialEq, Eq)]
enum LinePosition {
    Middle,
    Last,
}

/// This struct pairs the expanded lines of a string value with the source ends of decoded escape sequences.
struct ValueLines {
    lines: Vec<Line>,
    escape_ends: BTreeMap<Place, ByteInLine>,
}

/// Reports whether `ch` ends a line for `str.splitlines`.
fn is_line_boundary(ch: char) -> bool {
    matches!(ch, '\n' | '\r' | '\u{b}' | '\u{c}' | '\u{1c}'..='\u{1e}' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

/// Returns the lines of `value`, as `s.expandtabs(8).splitlines()` of `prepare_docstring` builds them.
/// A line break at the end of `value` leaves an empty last line, as the lines of the source did.
/// A tab retains the place of its character, which can be the `\t` of an escape.
/// `escape_ends` contains the end of the escape, in its source line, for the place of each decoded escape character.
/// A character of the source has no entry.
/// `fallback_line_number` is the source line number of a line that contains no character.
/// With `LineSplit::NewlineOnly`, only `\n` ends a line, as `str.split('\n')` of `inspect.cleandoc` does.
/// A `\r` is then a character that sets the column back to 0, as it does for `expandtabs`.
fn value_lines(value: &[ValueChar], fallback_line_number: u32, line_split: LineSplit) -> ValueLines {
    let mut lines = Vec::new();
    let mut escape_ends = BTreeMap::new();
    let mut current_line = Line::default();
    let mut column = 0usize;
    let mut chars = value.iter().peekable();
    while let Some(value_char) = chars.next() {
        let number = u32::try_from(value_char.line.get()).unwrap_or(u32::MAX);
        if current_line.number == 0 {
            current_line.number = number;
        }
        let is_break = match line_split {
            LineSplit::NewlineOnly => value_char.ch == '\n',
            LineSplit::AllBoundaries => is_line_boundary(value_char.ch),
        };
        if is_break {
            if value_char.ch == '\r' && chars.peek().is_some_and(|next| next.ch == '\n') {
                chars.next();
            }
            lines.push(std::mem::take(&mut current_line));
            // Python `str.expandtabs` resets the column only on `\n` and `\r`.
            // Other `splitlines` boundaries advance the column by 1.
            if matches!(value_char.ch, '\n' | '\r') {
                column = 0;
            } else {
                column += 1;
            }
            continue;
        }
        let place = Some(Place::new(value_char.line, value_char.start));
        if value_char.end - value_char.start != value_char.ch.len_utf8() {
            escape_ends.insert(Place::new(value_char.line, value_char.start), value_char.end);
        }
        if value_char.ch == '\t' {
            let spaces = 8 - column % 8;
            for step in 0..spaces {
                current_line.text.push(' ');
                current_line.cells.push(Cell { place, tab: if step == 0 { Tab::Head } else { Tab::Tail } });
            }
            column += spaces;
        } else {
            current_line.text.push(value_char.ch);
            current_line.cells.extend(std::iter::repeat_n(Cell { place, tab: Tab::None }, value_char.ch.len_utf8()));
            if value_char.ch == '\r' {
                column = 0;
            } else {
                column += 1;
            }
        }
    }
    if current_line.number == 0 {
        current_line.number = fallback_line_number;
    }
    lines.push(current_line);
    ValueLines { lines, escape_ends }
}

/// Returns the normalized lines that the reader passes to the parser.
/// `contents` contains the text of each line with its tabs expanded.
/// `escape_ends` contains, for each decoded escape place, the end of that escape in its source line.
fn finalize_lines(
    contents: Vec<Line>,
    escape_ends: &BTreeMap<Place, ByteInLine>,
    margin_handling: MarginHandling,
    post_dedent_split: PostDedentSplit,
) -> Vec<Line> {
    // Whitespace is every character for which `str.isspace` is true, as `docstring_lines` states.
    let indent = |line: &Line| line.text.chars().take_while(|&ch| is_space(ch)).count();
    let margin = match margin_handling {
        MarginHandling::Dedent => contents.iter().skip(1).filter(|line| !text::is_blank(&line.text)).map(indent).min(),
        MarginHandling::Preserve => None,
    };
    let mut lines = Vec::with_capacity(contents.len());
    let last_index = contents.len().saturating_sub(1);
    for (index, line) in contents.into_iter().enumerate() {
        let dedented_line = if margin_handling == MarginHandling::Dedent && index == 0 {
            line.slice_from(line.text.len() - text::lstrip(&line.text).len())
        } else if let Some(margin) = margin.filter(|_| index > 0) {
            line.drop_chars(margin)
        } else {
            line
        };
        let split_lines = match post_dedent_split {
            PostDedentSplit::SplitBoundaries => {
                let position = if index == last_index { LinePosition::Last } else { LinePosition::Middle };
                split_at_boundaries(&dedented_line, position, escape_ends)
            }
            PostDedentSplit::KeepLines => vec![dedented_line],
        };
        lines.extend(split_lines.into_iter().map(|piece| piece.rstrip()));
    }
    lines
}

/// Splits `line` at the line boundaries of `str.splitlines`, as `ModuleAnalyzer.analyze` does with the result of
/// `dedent_docstring` after margin removal.
/// A line before another one ended at a `\n` in the value, so a `\r` at its end is half of a `\r\n`.
/// Such a line also retains the empty line after a boundary at its end, and the last line does not.
fn split_at_boundaries(line: &Line, position: LinePosition, escape_ends: &BTreeMap<Place, ByteInLine>) -> Vec<Line> {
    let is_last_line = position == LinePosition::Last;
    let text = if !is_last_line && line.text.ends_with('\r') { &line.text[..line.text.len() - 1] } else { &line.text };
    let mut split_lines = Vec::new();
    let mut start = 0;
    for (offset, ch) in text.char_indices() {
        let is_literal_form_feed =
            ch == '\u{c}' && line.cells[offset].place.is_some_and(|place| !escape_ends.contains_key(&place));
        if is_line_boundary(ch) && !is_literal_form_feed {
            split_lines.push(line.slice(start, offset));
            start = offset + ch.len_utf8();
        }
    }
    // An empty last line has `start == text.len()`, so `text.is_empty()` retains that line in the result.
    if start < text.len() || !is_last_line || text.is_empty() {
        split_lines.push(line.slice(start, text.len()));
    }
    split_lines
}

#[cfg(test)]
mod tests;
