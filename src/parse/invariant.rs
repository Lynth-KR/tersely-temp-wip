// SPDX-License-Identifier: MIT
//! This module checks, in test builds, that the prose of a reader is the text of the author.
//!
//! Each character of a run of the kind `Prose` equals the character of the source at the place that the run records.
//! There are two exceptions.
//! One is a character reference that a reader decodes by the shared rule, as its parser decodes it.
//! The other is the escape of a Python docstring.
//! The decoded characters of a reference appear at the place of its `&`.
//!
//! A Python docstring is the value of its string literal.
//! Python decodes the escapes, and Sphinx and docutils read the result.
//! The extraction produces that value (`extract/value.rs`).
//! Each decoded character appears at the backslash of its escape, as a decoded reference appears at its `&`.
//! The check accepts the character at such a place when the escape decodes to it.
//! It does so only on docstring lines and for the docstring reader, so the exception applies to no other text.
//! A `Prose` character without a place is outside the invariant, so the check counts it and does not fail on it.
//!
//! `parse` runs `enforce` on the blocks of each reader, so every test that parses a file checks the invariant.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use html5gum::{Token, Tokenizer};

use crate::text::position::{ByteInLine, LineNumber};

use super::Settings;
use super::extract::{Comment, escape_at};
use super::ir::blocks::{BlockLead, Kind, ReaderOutput};
use super::ir::map::{Place, ProseMap};

/// This variable names a file that receives one line per violation and per unplaced character that `enforce` finds.
const LOG_VARIABLE: &str = "TERSELY_PROSE_INVARIANT_LOG";

/// This variable names the folder that the ignored test `the_prose_of_each_file_of_a_corpus_is_the_text_of_its_author`
/// reads.
const CORPUS_VARIABLE: &str = "TERSELY_PROSE_CORPUS";

/// This variable names the file that receives the findings of that test, one line each.
const REPORT_VARIABLE: &str = "TERSELY_PROSE_CORPUS_REPORT";

/// This variable lists the extensions of the files that the corpus test reads, such as `ts,tsx`.
/// Without it, that test reads every file.
const EXTENSIONS_VARIABLE: &str = "TERSELY_PROSE_CORPUS_EXTENSIONS";

/// This variable specifies the number of threads of the corpus test.
/// Without it, that test uses half of the cores.
const THREADS_VARIABLE: &str = "TERSELY_PROSE_CORPUS_THREADS";

/// This is the name of the reader of Python docstrings, whose prose is the value of the string and not source text.
const DOCSTRING_READER: &str = "docstring";

/// A violation is a character of a run of prose that differs from the character of the source at its place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Violation {
    pub(super) reader: String,
    pub(super) place: Place,
    pub(super) run: char,
    /// This is `None` when the place is outside the source or inside a character.
    pub(super) source: Option<char>,
}

/// These are the characters of a run of prose that have no place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Unplaced {
    pub(super) reader: String,
    pub(super) chars: String,
    pub(super) run: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum MapFaultKind {
    /// A character is not the source character at its place, not `*`, not a space, and not a decoded reference or
    /// escape.
    Char,
    /// A character place precedes or equals the place of the previous character in the unit.
    Order,
    /// A sentence span is outside the unit text, off a character boundary, or out of order.
    Sentence,
    /// A character other than a line feed has no source place.
    Unplaced,
}

impl MapFaultKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Char => "char",
            Self::Order => "order",
            Self::Sentence => "sentence",
            Self::Unplaced => "unplaced",
        }
    }
}

/// This struct describes a fault of the `ProseMap` that the rules read, after the unit step.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct MapFault {
    pub(super) kind: MapFaultKind,
    pub(super) place: Option<Place>,
    pub(super) detail: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Report {
    pub(super) violations: Vec<Violation>,
    pub(super) unplaced: Vec<Unplaced>,
    pub(super) map_faults: Vec<MapFault>,
    pub(super) lead_faults: Vec<LeadFault>,
}

/// This struct is the place of a character that the lead of a block excludes from the content of a line by mistake.
/// The block contains that character, or the block omits it and it belongs to no marker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct LeadFault {
    pub(super) reader: String,
    pub(super) place: Place,
}

impl Report {
    fn is_empty(&self) -> bool {
        self.violations.is_empty()
            && self.unplaced.is_empty()
            && self.map_faults.is_empty()
            && self.lead_faults.is_empty()
    }

    fn extend(&mut self, other: Self) {
        self.violations.extend(other.violations);
        self.unplaced.extend(other.unplaced);
        self.map_faults.extend(other.map_faults);
        self.lead_faults.extend(other.lead_faults);
    }
}

thread_local! {
    /// When this contains a report, `enforce` adds what it finds there and does not panic.
    static COLLECT: RefCell<Option<Report>> = const { RefCell::new(None) };
}

/// Returns the width of the character reference at the start of `rest`, which starts with `&`.
fn reference_width(rest: &str) -> usize {
    let bytes = rest.as_bytes();
    let mut width = 1;
    if bytes.get(1) == Some(&b'#') {
        width = 2;
        let is_hex = matches!(bytes.get(2), Some(b'x' | b'X'));
        width += usize::from(is_hex);
        while bytes.get(width).is_some_and(|byte| if is_hex { byte.is_ascii_hexdigit() } else { byte.is_ascii_digit() })
        {
            width += 1;
        }
    } else {
        while bytes.get(width).is_some_and(u8::is_ascii_alphanumeric) {
            width += 1;
        }
    }
    width + usize::from(bytes.get(width) == Some(&b';'))
}

/// Returns the texts that the character reference at the start of `rest` decodes to.
/// HTML decodes the reference by its table, and HTML maps the numbers 128 to 159 to the characters of Windows-1252.
/// CommonMark and XML decode a numeric reference to its code point, and to U+FFFD where that is 0 or not a character.
/// A reader decodes as its parser does, so either text passes.
/// It returns no text when `rest` starts with no character reference, or with a reference that decodes to itself.
fn decoded_references(rest: &str) -> Vec<String> {
    let Some(source) = rest.get(..reference_width(rest)) else {
        return Vec::new();
    };
    let mut html_text = String::new();
    for token in Tokenizer::new(source).flatten() {
        if let Token::String(string) = token {
            html_text.push_str(&String::from_utf8_lossy(&string.value));
        }
    }
    let mut decoded_texts: Vec<String> = Vec::new();
    if !html_text.is_empty() && html_text != source {
        decoded_texts.push(html_text);
    }
    if let Some(digits) = source.strip_prefix("&#").and_then(|tail| tail.strip_suffix(';')) {
        let code_point = match digits.strip_prefix(['x', 'X']) {
            Some(hex_digits) => u32::from_str_radix(hex_digits, 16).ok(),
            None => digits.parse().ok(),
        };
        if let Some(code_point) = code_point {
            let ch = char::from_u32(code_point).filter(|&ch| ch != '\0').unwrap_or('\u{FFFD}');
            if !decoded_texts.iter().any(|text| *text == ch.to_string()) {
                decoded_texts.push(ch.to_string());
            }
        }
    }
    decoded_texts
}

/// Returns each violation of the invariant in `output`, a read of `source` by the reader `reader`.
/// It also returns each fault of the leads and each prose character without a place.
pub(super) fn check(reader: &str, source: &str, output: &ReaderOutput) -> Report {
    let lines: Vec<&str> = source.split('\n').collect();
    let mut report = Report { lead_faults: lead_faults_of(reader, &lines, output), ..Report::default() };
    for run in output.blocks.iter().flat_map(|block| &block.runs).filter(|run| run.kind == Kind::Prose) {
        let chars: Vec<(usize, char)> = run.text.char_indices().collect();
        let place_at = |byte_offset: usize| run.places.get(byte_offset).copied().flatten();
        let mut unplaced_chars = String::new();
        let mut index = 0;
        while index < chars.len() {
            let (byte_offset, ch) = chars[index];
            let Some(place) = place_at(byte_offset) else {
                unplaced_chars.push(ch);
                index += 1;
                continue;
            };
            let source_tail = source_tail_at(&lines, place);
            let source_char = source_tail.and_then(|tail| tail.chars().next());
            if source_char == Some(ch) {
                index += 1;
                continue;
            }
            if let Some(reference_tail) = source_tail.filter(|tail| tail.starts_with('&')) {
                // A reference can decode to several characters, which all appear at the place of its `&`.
                let same_place_count =
                    chars[index..].iter().take_while(|&&(next_offset, _)| place_at(next_offset) == Some(place)).count();
                let is_decoded = decoded_references(reference_tail).into_iter().any(|decoded_text| {
                    let mut decoded_chars = decoded_text.chars();
                    chars[index..index + same_place_count]
                        .iter()
                        .all(|&(_, character)| decoded_chars.next() == Some(character))
                        && decoded_chars.next().is_none()
                });
                if same_place_count > 0 && is_decoded {
                    index += same_place_count;
                    continue;
                }
            }
            // The docstring reader produces the string value, so a character can appear at its escape.
            if reader == DOCSTRING_READER && source_tail.and_then(escape_at) == Some(ch) {
                index += 1;
                continue;
            }
            report.violations.push(Violation { reader: reader.to_string(), place, run: ch, source: source_char });
            index += 1;
        }
        if !unplaced_chars.is_empty() {
            report.unplaced.push(Unplaced { reader: reader.to_string(), chars: unplaced_chars, run: run.text.clone() });
        }
    }
    report
}

/// Returns each fault of the leads in `output`, a read of `lines` by the reader `reader`.
/// Before the content of a line, each character of the block is a fault.
/// The first character of the source there that belongs to no marker is a fault too.
/// If a line has no entry in the lead, it has no content, so each character of the block on it is a fault.
/// A blank is not content, so it is not a fault.
fn lead_faults_of(reader: &str, lines: &[&str], output: &ReaderOutput) -> Vec<LeadFault> {
    let mut faults = Vec::new();
    for block in &output.blocks {
        faults.extend(
            skipped_text_places(&block.lead, lines).map(|place| LeadFault { reader: reader.to_string(), place }),
        );
        for run in block.runs.iter().filter(|run| matches!(run.kind, Kind::Prose | Kind::Masked)) {
            for (offset, _) in run.text.char_indices().filter(|(_, ch)| !ch.is_whitespace()) {
                if let Some(place) = run.places.get(offset).copied().flatten()
                    && block.lead.content_starts.get(&place.line).is_none_or(|&start| place.offset < start)
                {
                    faults.push(LeadFault { reader: reader.to_string(), place });
                }
            }
        }
    }
    faults
}

/// Returns, for each line of `lead`, the place of the first non-marker character before the content of the line.
/// On the first line, the text from the start of the block can contain the marker of a list item.
/// On a later line, only comment syntax, the markers of block quotes and blanks precede the content.
fn skipped_text_places<'a>(lead: &'a BlockLead, lines: &'a [&str]) -> impl Iterator<Item = Place> + 'a {
    lead.content_starts.iter().enumerate().filter_map(|(index, (&line_number, &content_start))| {
        let line = lines.get(line_number.index())?;
        let (text_start, is_marker): (ByteInLine, fn(char) -> bool) = if index == 0 {
            (lead.start, |ch| !matches!(ch, '{' | '<' | '@' | '\\'))
        } else {
            (ByteInLine::ZERO, |ch| ch.is_whitespace() || "*/!#>-;%\"'|=:".contains(ch))
        };
        let offset = line.get(text_start.get()..content_start.get())?.find(|ch| !is_marker(ch))?;
        Some(Place { line: line_number, offset: text_start + offset })
    })
}

/// Returns the text of `lines` from `place` to the end of its line.
fn source_tail_at<'a>(lines: &[&'a str], place: Place) -> Option<&'a str> {
    lines.get(place.line.index()).and_then(|line| line.get(place.offset.get()..))
}

/// Returns each fault of `prose`, the units that `parse` produces for `source`.
/// A character with a place is the character of the source there, a `*` that masks it, or the character that a
/// reference there represents.
/// It can also be a blank that the comment layer places there.
/// On a line of `escape_lines`, it can also be the character that an escape there represents.
/// The places of a unit follow the order of the source.
/// The sentences of a unit are spans of its text in order.
pub(super) fn check_map(source: &str, prose: &ProseMap, escape_lines: &BTreeSet<LineNumber>) -> Report {
    let lines: Vec<&str> = source.split('\n').collect();
    let mut report = Report::default();
    for unit in &prose.units {
        let places = unit.places();
        let chars: Vec<(usize, char)> = unit.text.char_indices().collect();
        let mut previous_place: Option<Place> = None;
        let mut index = 0;
        while index < chars.len() {
            let (byte_offset, ch) = chars[index];
            let Some(place) = places.get(byte_offset).copied().flatten() else {
                if ch != '\n' {
                    report.map_faults.push(MapFault {
                        kind: MapFaultKind::Unplaced,
                        place: None,
                        detail: format!("{ch:?} in {:?}", unit.text),
                    });
                }
                index += 1;
                continue;
            };
            if previous_place.is_some_and(|before| place <= before) {
                report.map_faults.push(MapFault {
                    kind: MapFaultKind::Order,
                    place: Some(place),
                    detail: format!("after {previous_place:?} in {:?}", unit.text),
                });
            }
            let rest = source_tail_at(&lines, place);
            let source_char = rest.and_then(|tail| tail.chars().next());
            let same_place_count = chars[index..]
                .iter()
                .take_while(|&&(next_offset, _)| places.get(next_offset).copied().flatten() == Some(place))
                .count()
                .max(1);
            let is_decoded = same_place_count > 1 || source_char != Some(ch);
            let is_valid = source_char == Some(ch)
                || ch == '*'
                || ch == ' '
                || escape_lines.contains(&place.line) && rest.and_then(escape_at) == Some(ch)
                || rest.filter(|tail| tail.starts_with('&')).is_some_and(|tail| {
                    decoded_references(tail).into_iter().any(|decoded_text| {
                        let mut decoded_chars = decoded_text.chars();
                        chars[index..index + same_place_count]
                            .iter()
                            .all(|&(_, character)| decoded_chars.next() == Some(character))
                            && decoded_chars.next().is_none()
                    })
                });
            if !is_valid {
                report.map_faults.push(MapFault {
                    kind: MapFaultKind::Char,
                    place: Some(place),
                    detail: format!("{ch:?} where the source has {source_char:?} in {:?}", unit.text),
                });
            }
            previous_place = Some(place);
            index += if is_decoded && is_valid && same_place_count > 1 { same_place_count } else { 1 };
        }
        let mut previous_end = 0;
        for span in &unit.sentences {
            let start = span.start.get();
            let span_end = span.end.get();
            let is_valid = start >= previous_end
                && start <= span_end
                && span_end <= unit.text.len()
                && unit.text.is_char_boundary(start)
                && unit.text.is_char_boundary(span_end);
            if !is_valid {
                report.map_faults.push(MapFault {
                    kind: MapFaultKind::Sentence,
                    place: None,
                    detail: format!("{start}..{span_end} after {previous_end} in {:?}", unit.text),
                });
            }
            previous_end = previous_end.max(span_end);
        }
    }
    report
}

/// Checks `prose`, the units that `parse` produces for `source`, as `enforce` checks the blocks of a reader.
#[expect(clippy::let_underscore_must_use, reason = "a write to a String cannot fail")]
pub(super) fn enforce_map(source: &str, prose: &ProseMap, escape_lines: &BTreeSet<LineNumber>) {
    let report = check_map(source, prose, escape_lines);
    if report.is_empty() {
        return;
    }
    if let Some(path) = std::env::var_os(LOG_VARIABLE) {
        log(Path::new(&path), source, &report);
    }
    let was_collected =
        COLLECT.with(|slot| slot.borrow_mut().as_mut().map(|reports| reports.extend(report.clone())).is_some());
    if was_collected {
        return;
    }
    let mut message =
        format!("the units of the rules do not contain the text of the author: {} fault(s)\n", report.map_faults.len());
    for fault in report.map_faults.iter().take(8) {
        let _ = writeln!(message, "  {} at {:?}: {}", fault.kind.as_str(), fault.place, fault.detail);
    }
    assert!(report.map_faults.is_empty(), "{message}");
}

/// Checks `output`, a read of `source` by the reader `reader`.
/// It panics on a violation or on a fault of a lead, unless a corpus test collects them.
/// When the variable `TERSELY_PROSE_INVARIANT_LOG` names a file, it appends one line to that file for each finding.
#[expect(clippy::let_underscore_must_use, reason = "a write to a String cannot fail")]
pub(super) fn enforce(reader: &str, source: &str, output: &ReaderOutput) {
    let report = check(reader, source, output);
    if report.is_empty() {
        return;
    }
    if let Some(path) = std::env::var_os(LOG_VARIABLE) {
        log(Path::new(&path), source, &report);
    }
    let was_collected =
        COLLECT.with(|slot| slot.borrow_mut().as_mut().map(|reports| reports.extend(report.clone())).is_some());
    if was_collected {
        return;
    }
    assert!(
        report.lead_faults.is_empty(),
        "the reader `{reader}` places the content of a line after a character that is not a marker, at {:?}",
        report.lead_faults
    );
    if report.violations.is_empty() {
        return;
    }
    let lines: Vec<&str> = source.split('\n').collect();
    let mut message = format!(
        "the prose of the reader `{reader}` is not the text of the author: {} violation(s)\n",
        report.violations.len()
    );
    for violation in report.violations.iter().take(8) {
        let line = lines.get(violation.place.line.index()).copied().unwrap_or("");
        let _ = writeln!(
            message,
            "  line {} offset {}: the run has {:?}, the source has {:?}\n    {line:?}",
            violation.place.line, violation.place.offset, violation.run, violation.source
        );
    }
    assert!(report.violations.is_empty(), "{message}");
}

#[expect(
    clippy::let_underscore_must_use,
    reason = "a write to a String cannot fail, and a failed write of the log changes no result"
)]
fn log(path: &Path, source: &str, report: &Report) {
    let mut log_text = String::new();
    for violation in &report.violations {
        let _ = writeln!(
            log_text,
            "violation\t{}\t{}:{}\t{:?}\t{:?}\t{source:?}",
            violation.reader, violation.place.line, violation.place.offset, violation.run, violation.source
        );
    }
    for unplaced in &report.unplaced {
        let _ =
            writeln!(log_text, "unplaced\t{}\t{:?}\t{:?}\t{source:?}", unplaced.reader, unplaced.chars, unplaced.run);
    }
    for LeadFault { reader, place } in &report.lead_faults {
        let _ = writeln!(log_text, "lead\t{reader}\t{}:{}\t{source:?}", place.line, place.offset);
    }
    for fault in &report.map_faults {
        let _ = writeln!(log_text, "map\t{}\t{:?}\t{:?}\t{source:?}", fault.kind.as_str(), fault.place, fault.detail);
    }
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = file.write_all(log_text.as_bytes());
    }
}

/// Returns the numbers of the source lines of the Python docstrings among `comments`.
/// The text of a docstring is a value, so an escape means its character there.
/// The docstring reader also reads a `#:` comment, which is not a string literal, so its text has no escapes.
pub(super) fn docstring_lines(comments: &[Comment], settings: &Settings<'_>) -> BTreeSet<LineNumber> {
    comments
        .iter()
        .filter(|comment| comment.form.is_docstring() && reader_of(comment, settings) == DOCSTRING_READER)
        .flat_map(|comment| comment.lines.iter().map(|line| line.number))
        .collect()
}

/// Returns the name of the reader that `parse` uses for `comment`.
/// It follows the choice of `read_comments`.
pub(super) fn reader_of(comment: &Comment, settings: &Settings<'_>) -> &'static str {
    super::doc_format(comment, settings.formats).map_or("plain", |format| format.key)
}

fn collect_files(folder: &Path, files: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    paths.sort();
    for path in paths {
        match std::fs::symlink_metadata(&path) {
            Ok(metadata) if metadata.is_dir() => collect_files(&path, files),
            Ok(metadata) if metadata.is_file() => files.push(path),
            _ => {}
        }
    }
}

struct CollectedInvariant {
    report: Report,
    panic_message: Option<String>,
}

/// Runs `parse` with the check on `text`, collects what it finds instead of panicking, and returns it.
fn collect(path: &str, text: &str) -> CollectedInvariant {
    COLLECT.with(|slot| *slot.borrow_mut() = Some(Report::default()));
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        super::parse_named(path, text, &Settings::defaults());
    }));
    let report = COLLECT.with(|slot| slot.borrow_mut().take()).unwrap_or_default();
    let panic_message = outcome.err().map(|payload| {
        payload
            .downcast_ref::<&str>()
            .map(ToString::to_string)
            .or_else(|| payload.downcast_ref::<String>().cloned())
            .unwrap_or_default()
    });
    CollectedInvariant { report, panic_message }
}

#[cfg(test)]
mod tests {
    use std::error::Error;

    use std::sync::Arc;

    use rayon::prelude::*;

    use super::super::ir::blocks::{Block, Run};
    use super::super::ir::map::Scope;
    use super::*;

    /// Returns a reader output of one run of prose, where `offsets` specifies the offset in line 1 of each character.
    fn reader_output_of(text: &str, offsets: &[usize]) -> ReaderOutput {
        let line = LineNumber::FIRST;
        let mut places = Vec::new();
        for (ch, &offset) in text.chars().zip(offsets) {
            places.extend(std::iter::repeat_n(Some(Place::new(line, ByteInLine::new(offset))), ch.len_utf8()));
        }
        let block = Block::of_runs(Scope::Paragraph, vec![Run::new(Kind::Prose, text.to_string(), places)]);
        ReaderOutput { blocks: vec![block], ..ReaderOutput::default() }
    }

    #[test]
    fn a_run_that_is_the_text_of_the_source_passes() {
        let output = reader_output_of("a é b", &[0, 1, 2, 4, 5]);
        assert_eq!(check("test", "a é b", &output), Report::default());
    }

    #[test]
    fn a_rewritten_character_is_a_violation() {
        let output = reader_output_of("a_b", &[0, 1, 2]);
        let report = check("test", "a-b", &output);
        assert_eq!(
            report.violations,
            [Violation { reader: "test".to_string(), place: Place::on(1, 1), run: '_', source: Some('-') }]
        );
        assert_eq!(report.unplaced, Vec::new());
    }

    #[test]
    fn a_place_outside_the_source_is_a_violation_without_a_source_character() {
        let output = reader_output_of("ab", &[0, 5]);
        assert_eq!(
            check("test", "ab", &output).violations.iter().map(|violation| violation.source).collect::<Vec<_>>(),
            [None]
        );
    }

    #[test]
    fn a_decoded_reference_at_the_place_of_its_ampersand_passes() {
        // The `<` is at the `&` of `&lt;`, and `x` is the character after the reference.
        let output = reader_output_of("a<x", &[0, 1, 5]);
        assert_eq!(check("test", "a&lt;x", &output), Report::default());
        let output = reader_output_of("a\u{e9}", &[0, 1]);
        assert_eq!(check("test", "a&#xe9;", &output), Report::default());
    }

    #[test]
    fn a_numeric_reference_passes_as_html_or_as_commonmark_decodes_it() {
        // HTML maps 130 to U+201A of Windows-1252, and CommonMark and XML retain the code point U+0082.
        for decoded in ['\u{201a}', '\u{82}'] {
            let output = reader_output_of(&format!("a{decoded}"), &[0, 1]);
            assert_eq!(check("test", "a&#130;", &output), Report::default());
        }
        let output = reader_output_of("a\u{83}", &[0, 1]);
        assert_eq!(check("test", "a&#130;", &output).violations.len(), 1);
    }

    /// Returns a map of one unit of `text`, where `offsets` specifies the offset in line 1 of each character.
    fn prose_map_of(text: &str, offsets: &[Option<usize>], sentences: Vec<super::super::ir::map::Span>) -> ProseMap {
        let line = LineNumber::FIRST;
        let mut places = Vec::new();
        for (ch, offset) in text.chars().zip(offsets) {
            places.extend(std::iter::repeat_n(
                offset.map(|offset| Place::new(line, ByteInLine::new(offset))),
                ch.len_utf8(),
            ));
        }
        let unit = super::super::ir::map::Unit::new(Scope::Paragraph, text.to_string(), places, sentences);
        ProseMap { units: vec![unit], lists: Vec::new(), ..ProseMap::default() }
    }

    #[test]
    fn a_unit_of_source_characters_masks_and_a_line_feed_passes() {
        // The unit masks `b`, and the line feed that joins two lines has no place.
        let prose_map =
            prose_map_of("a * c\nd", &[Some(0), Some(1), Some(2), Some(3), Some(4), None, Some(6)], Vec::new());
        assert_eq!(check_map("a b c d", &prose_map, &BTreeSet::new()), Report::default());
    }

    #[test]
    fn a_unit_with_another_character_a_place_out_of_order_or_a_bad_sentence_fails() {
        let fault_kinds = |report: Report| report.map_faults.iter().map(|fault| fault.kind).collect::<Vec<_>>();
        assert_eq!(
            fault_kinds(check_map(
                "a-b",
                &prose_map_of("a_b", &[Some(0), Some(1), Some(2)], Vec::new()),
                &BTreeSet::new()
            )),
            [MapFaultKind::Char]
        );
        assert_eq!(
            fault_kinds(check_map("ab", &prose_map_of("ba", &[Some(1), Some(0)], Vec::new()), &BTreeSet::new())),
            [MapFaultKind::Order]
        );
        let span = super::super::ir::map::Span::from_bytes(1, 9);
        assert_eq!(
            fault_kinds(check_map("ab", &prose_map_of("ab", &[Some(0), Some(1)], vec![span]), &BTreeSet::new())),
            [MapFaultKind::Sentence]
        );
        assert_eq!(
            fault_kinds(check_map("ab", &prose_map_of("aXb", &[Some(0), None, Some(1)], Vec::new()), &BTreeSet::new())),
            [MapFaultKind::Unplaced]
        );
    }

    #[test]
    fn a_decoded_escape_of_a_docstring_at_the_place_of_its_backslash_passes_for_the_reader_of_docstrings_only() {
        // The tab is at the `\` of `\t`, and `x` is the character after the escape.
        let output = reader_output_of("a\tx", &[0, 1, 3]);
        assert_eq!(check("docstring", "a\\tx", &output), Report::default());
        assert_eq!(check("markdown", "a\\tx", &output).violations.len(), 1);
        assert_eq!(check("plain", "a\\tx", &output).violations.len(), 1);
        // The escape must decode to the character of the run.
        let output = reader_output_of("a\nx", &[0, 1, 3]);
        assert_eq!(check("docstring", "a\\tx", &output).violations.len(), 1);
        let output = reader_output_of("a\u{2022}x", &[0, 1, 11]);
        assert_eq!(check("docstring", "a\\N{BULLET}x", &output), Report::default());
    }

    #[test]
    fn a_unit_of_a_docstring_accepts_a_decoded_escape_on_the_lines_that_it_names() {
        let prose_map = prose_map_of("a\tx", &[Some(0), Some(1), Some(3)], Vec::new());
        assert_eq!(check_map("a\\tx", &prose_map, &BTreeSet::from([LineNumber::FIRST])), Report::default());
        assert_eq!(check_map("a\\tx", &prose_map, &BTreeSet::from([LineNumber::new(2)])).map_faults.len(), 1);
        assert_eq!(check_map("a\\tx", &prose_map, &BTreeSet::new()).map_faults.len(), 1);
    }

    #[test]
    fn a_reference_decodes_only_to_its_own_character() {
        let output = reader_output_of("a>x", &[0, 1, 5]);
        assert_eq!(check("test", "a&lt;x", &output).violations.len(), 1);
        let output = reader_output_of("a<x", &[0, 1, 2]);
        assert_eq!(check("test", "a-x", &output).violations.len(), 1);
    }

    #[test]
    fn a_character_before_the_content_of_its_line_is_a_fault_and_so_is_one_of_a_line_with_no_content() {
        let lead_fault_places = |output: &ReaderOutput| -> Vec<Place> {
            check("test", "a b", output).lead_faults.iter().map(|fault| fault.place).collect()
        };
        let mut output = reader_output_of("a b", &[0, 1, 2]);
        let mut lead = BlockLead::clone(&output.blocks[0].lead);
        lead.content_starts.insert(LineNumber::FIRST, ByteInLine::new(1));
        output.blocks[0].lead = Arc::new(lead);
        assert_eq!(lead_fault_places(&output), [Place::on(1, 0)]);
        output.blocks[0].lead = Arc::default();
        assert_eq!(lead_fault_places(&output), [Place::on(1, 0), Place::on(1, 2)]);
    }

    #[test]
    fn text_other_than_a_marker_before_the_content_of_a_line_is_a_fault() {
        let lead_fault_places = |source: &str, starts: [usize; 2]| -> Vec<Place> {
            let mut output = reader_output_of("", &[]);
            let content_starts = [1, 2].map(LineNumber::new).into_iter().zip(starts.map(ByteInLine::new)).collect();
            output.blocks[0].lead = Arc::new(BlockLead { content_starts, ..BlockLead::default() });
            check("test", source, &output).lead_faults.iter().map(|fault| fault.place).collect()
        };
        assert_eq!(lead_fault_places("- a\n  > b", [2, 4]), []);
        assert_eq!(lead_fault_places("- a\n  > {@x b}", [2, 8]), [Place::on(2, 4)]);
        assert_eq!(lead_fault_places("- {@x a}\n  b", [6, 2]), [Place::on(1, 2)]);
    }

    #[test]
    fn a_character_without_a_place_is_counted_apart() {
        let places = vec![Some(Place::on(1, 0)), None];
        let block = Block::of_runs(Scope::Paragraph, vec![Run::new(Kind::Prose, "ab".to_string(), places)]);
        let report = check("test", "a", &ReaderOutput { blocks: vec![block], ..ReaderOutput::default() });
        assert_eq!(report.violations, Vec::new());
        assert_eq!(
            report.unplaced,
            [Unplaced { reader: "test".to_string(), chars: "b".to_string(), run: "ab".to_string() }]
        );
    }

    #[test]
    #[should_panic(expected = "the run has '_', the source has Some('-')")]
    fn enforce_fails_on_a_violation() {
        enforce("test", "a-b", &reader_output_of("a_b", &[0, 1, 2]));
    }

    #[test]
    fn the_parse_of_a_file_preserves_the_invariant() {
        let settings = Settings::defaults();
        assert!(super::super::parse_named("a.md", "A *plain* &amp; `code` sentence.\n", &settings).is_some());
        assert!(super::super::parse_named("a.rs", "/// A sentence &lt; here.\nfn f() {}\n", &settings).is_some());
    }

    /// The text of the environment variable `TERSELY_PROSE_CORPUS` names a folder.
    /// The test parses each file under it and fails on a violation.
    /// It writes each violation and each unplaced character to the file that `TERSELY_PROSE_CORPUS_REPORT` names.
    /// `TERSELY_PROSE_CORPUS_EXTENSIONS` lists the extensions of the files that the test reads.
    /// `TERSELY_PROSE_CORPUS_THREADS` sets the number of threads.
    /// Run it as `cargo test --release --lib -- --ignored the_prose_of_each_file_of_a_corpus`, since a debug build is
    /// several times slower on a corpus.
    #[test]
    #[ignore = "reads the folder that the variable TERSELY_PROSE_CORPUS names"]
    fn the_prose_of_each_file_of_a_corpus_is_the_text_of_its_author() -> Result<(), Box<dyn Error>> {
        struct FileResult {
            name: String,
            collected: CollectedInvariant,
            was_read: bool,
        }

        let folder = std::env::var_os(CORPUS_VARIABLE).ok_or("the variable TERSELY_PROSE_CORPUS names no folder")?;
        let mut files = Vec::new();
        collect_files(Path::new(&folder), &mut files);
        if let Some(list) = std::env::var_os(EXTENSIONS_VARIABLE) {
            let list = list.to_string_lossy().to_string();
            let wanted: Vec<&str> = list.split(',').map(str::trim).filter(|ext| !ext.is_empty()).collect();
            files.retain(|path| path.extension().is_some_and(|ext| wanted.iter().any(|want| ext == *want)));
        }
        let cores = std::thread::available_parallelism().map_or(4, std::num::NonZero::get);
        let threads =
            std::env::var(THREADS_VARIABLE).ok().and_then(|text| text.parse().ok()).unwrap_or(cores / 2).max(1);
        let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).build()?;
        let results: Vec<FileResult> = pool.install(|| {
            files
                .par_iter()
                .map(|path| {
                    let name = path.strip_prefix(&folder).unwrap_or(path).display().to_string();
                    let empty = || FileResult {
                        name: name.clone(),
                        collected: CollectedInvariant { report: Report::default(), panic_message: None },
                        was_read: false,
                    };
                    let Ok(bytes) = std::fs::read(path) else {
                        return empty();
                    };
                    if super::super::is_binary(&bytes) {
                        return empty();
                    }
                    let Ok(text) = String::from_utf8(bytes) else {
                        return empty();
                    };
                    let collected = collect(&name, &text);
                    FileResult { name, collected, was_read: true }
                })
                .collect()
        });
        let mut violation_count_by_reader: BTreeMap<String, usize> = BTreeMap::new();
        let mut unplaced_char_count_by_reader: BTreeMap<String, usize> = BTreeMap::new();
        let mut map_fault_count_by_kind: BTreeMap<MapFaultKind, usize> = BTreeMap::new();
        let mut lead_fault_count_by_reader: BTreeMap<String, usize> = BTreeMap::new();
        let mut read_count = 0;
        let mut report_text = String::new();
        for FileResult { name, collected, was_read } in &results {
            read_count += usize::from(*was_read);
            if let Some(message) = &collected.panic_message {
                writeln!(report_text, "panic\t{name}\t{message:?}")?;
            }
            for violation in &collected.report.violations {
                *violation_count_by_reader.entry(violation.reader.clone()).or_default() += 1;
                writeln!(
                    report_text,
                    "violation\t{name}\t{}\t{}:{}\t{:?}\t{:?}",
                    violation.reader, violation.place.line, violation.place.offset, violation.run, violation.source
                )?;
            }
            for unplaced in &collected.report.unplaced {
                *unplaced_char_count_by_reader.entry(unplaced.reader.clone()).or_default() +=
                    unplaced.chars.chars().count();
                writeln!(
                    report_text,
                    "unplaced\t{name}\t{}\t{:?}\t{:?}",
                    unplaced.reader, unplaced.chars, unplaced.run
                )?;
            }
            for LeadFault { reader, place } in &collected.report.lead_faults {
                *lead_fault_count_by_reader.entry(reader.clone()).or_default() += 1;
                writeln!(report_text, "lead\t{name}\t{reader}\t{}:{}", place.line, place.offset)?;
            }
            for fault in &collected.report.map_faults {
                *map_fault_count_by_kind.entry(fault.kind).or_default() += 1;
                writeln!(report_text, "map\t{name}\t{}\t{:?}\t{:?}", fault.kind.as_str(), fault.place, fault.detail)?;
            }
        }
        writeln!(report_text, "files\t{}\tread\t{read_count}", files.len())?;
        writeln!(report_text, "violations by reader\t{violation_count_by_reader:?}")?;
        writeln!(report_text, "unplaced characters by reader\t{unplaced_char_count_by_reader:?}")?;
        writeln!(report_text, "faults of the leads by reader\t{lead_fault_count_by_reader:?}")?;
        writeln!(report_text, "faults of the units by kind\t{map_fault_count_by_kind:?}")?;
        if let Some(path) = std::env::var_os(REPORT_VARIABLE) {
            std::fs::write(path, &report_text)?;
        }
        assert!(
            violation_count_by_reader.is_empty()
                && lead_fault_count_by_reader.is_empty()
                && map_fault_count_by_kind.is_empty(),
            "{} violation(s) by reader: {violation_count_by_reader:?}; {unplaced_char_count_by_reader:?} characters without a place; \
             faults of the leads: {lead_fault_count_by_reader:?}; faults of the units: {map_fault_count_by_kind:?}",
            violation_count_by_reader.values().sum::<usize>()
        );
        Ok(())
    }
}
