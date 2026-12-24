// SPDX-License-Identifier: MIT AND Apache-2.0
//! This module converts a JSDoc comment into the texts that JSDoc 4.0.5 reads its tags from.
//! JSDoc splits the comment at each `@also`, and `unwrap` removes the margin of each part.
//! Each byte of a text retains its source place, and the line feed between two lines has none.
//!
//! This file ports code of JSDoc (Apache License 2.0), and Tersely changed it.

use std::ops::Range;

use crate::parse::extract::Comment;
use crate::parse::markdown::Source;

/// Reports whether `ch` matches `\s` in a regular expression of JavaScript.
/// ECMAScript counts its `WhiteSpace` and `LineTerminator` there, which differ from `char::is_whitespace`.
/// U+FEFF matches `\s`, and U+0085 does not.
pub(super) fn is_space(ch: char) -> bool {
    matches!(
        ch,
        '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}'
    )
}

/// Reports whether `ch` ends a line in JavaScript: `^` with the flag `m` matches after it, and `.` does not match it.
pub(super) fn ends_line(ch: char) -> bool {
    matches!(ch, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

/// Reports whether `^` with the flag `m` matches at the byte `at` of `text`, whose input starts at the byte `start`.
pub(super) fn starts_line(text: &str, start: usize, at: usize) -> bool {
    at == start || text[..at].chars().next_back().is_some_and(ends_line)
}

/// Returns the end of the run of `\s` that starts at the byte `at` of `text`, before the byte `end`.
pub(super) fn space_end(text: &str, at: usize, end: usize) -> usize {
    text[at..end].char_indices().find(|&(_, ch)| !is_space(ch)).map_or(end, |(offset, _)| at + offset)
}

/// Returns `range` without the `\s` at its ends, as `String.prototype.trim` and `/^\s+|\s+$/g` remove them.
pub(super) fn trim(text: &str, range: Range<usize>) -> Range<usize> {
    let start = space_end(text, range.start, range.end);
    let retained = text[start..range.end].trim_end_matches(is_space).len();
    start..start + retained
}

/// This enum records whether a comment part ends at the closing `*/` marker.
#[derive(Clone, Copy, PartialEq, Eq)]
enum CloserMarker {
    Present,
    Absent,
}

/// This enum records whether a comment part is the first part after `/**` or follows an `@also`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum PartPosition {
    First,
    Subsequent,
}

/// Returns the texts of `comment`, which opens with `/**`.
///
/// `jsdocCommentFound` and `symbolFound` in `lib/jsdoc/src/handlers.js` split the comment at `/@also\b/` first.
/// So `@also` ends a part also within a line, and also within a word such as `me@also.org`.
/// Then `unwrap` in `lib/jsdoc/doclet.js` reads each part on its own.
/// So the first part and any later part starting with `/**` lose a comment opener.
/// For the same reason, only the last part loses the comment closer.
/// Each part also starts a line for the margin.
pub(super) fn texts_of(comment: &Comment) -> Vec<Source> {
    let mut raw = Source::default();
    for (index, line) in comment.lines.iter().enumerate() {
        if index > 0 {
            raw.text.push('\n');
            raw.places.push(None);
        }
        raw.places.extend(line.places());
        raw.text.push_str(&line.text_with_syntax);
    }
    let opener = comment.syntax_opener().len().min(raw.text.len());
    // Guard against `/**/`, where the opener and closer overlap and `before` is shorter than `opener`.
    // `unwrap` replaces `/\**\*\/$/`, the comment closer with the stars before it, with an end marker.
    let close = raw.text.strip_suffix("*/").filter(|_| raw.text.len() >= opener + 2).map(|before| {
        let stars = before[opener..].len() - before[opener..].trim_end_matches('*').len();
        before.len() - stars
    });
    let end = close.unwrap_or(raw.text.len());
    let mut bounds = vec![opener];
    let mut at = opener;
    while let Some(offset) = raw.text[at..end].find("@also") {
        let separator = at + offset;
        let after = separator + "@also".len();
        if raw.text[after..].chars().next().is_none_or(|ch| !(ch.is_ascii_alphanumeric() || ch == '_')) {
            bounds.extend([separator, after]);
        }
        at = after;
    }
    bounds.push(end);
    let mut removed = vec![false; raw.text.len()];
    let pieces = bounds.len() / 2;
    let mut parts = Vec::with_capacity(pieces);
    for piece in 0..pieces {
        let range = bounds[2 * piece]..bounds[2 * piece + 1];
        let closer_marker =
            if piece + 1 == pieces && close.is_some() { CloserMarker::Present } else { CloserMarker::Absent };
        let position = if piece == 0 { PartPosition::First } else { PartPosition::Subsequent };
        unwrap(&raw.text, range.clone(), closer_marker, position, &mut removed);
        let mut part = Source::default();
        for (offset, ch) in raw.text[range.clone()].char_indices() {
            let at = range.start + offset;
            if !removed[at] {
                part.text.push(ch);
                part.places.extend_from_slice(&raw.places[at..at + ch.len_utf8()]);
            }
        }
        parts.push(part);
    }
    parts
}

/// Marks in `removed` the bytes of `range` of `text` that `unwrap` in `lib/jsdoc/doclet.js` removes.
/// `closer_marker` is `CloserMarker::Present` when the comment closer appeared at the end of `range`.
/// In that case, `unwrap` places `\Z` there.
/// `position` is `PartPosition::First` for the part that starts the comment, whose comment opener the caller removed.
///
/// `unwrap` runs four replacements on the source of each part that `@also` leaves:
/// - `/^\/\*\*+/` removes `/**` and the stars after it at the start of the text.
/// - `/\**\*\/$/` removes the comment closer and the stars before it at the end of the text.
///   It places the end marker `\Z` there.
/// - `/^\s*(\* ?|\\Z)/gm` removes the margin of each line.
///   The margin is the blanks at its start and one star and one space, or the end marker.
///   `\s` also matches a line feed.
///   So `/^\s*(\* ?|\\Z)/gm` removes a line of blanks without a star with the margin of the next line.
///   The paragraphs on either side of such a line join, as a run of JSDoc 4.0.5 shows.
///   A line without a star retains its indent.
/// - `/\s*\\Z$/g` removes the end marker with the blanks before it, at the end of the text.
///   It also removes a `\Z` of the source at the end of a part.
///   It does so because the expression does not distinguish it from the end marker.
///   So the end of each part loses it, not only the last one.
///
/// `/^\s*(\* ?|\\Z)/gm` removes a `\Z` of the source at the start of a line with the margin for the same reason.
fn unwrap(text: &str, range: Range<usize>, closer_marker: CloserMarker, position: PartPosition, removed: &mut [bool]) {
    let bytes = text.as_bytes();
    let end = range.end;
    let mut has_end_marker = closer_marker == CloserMarker::Present;
    let mut at = range.start;
    if position == PartPosition::Subsequent && text[at..end].starts_with("/**") {
        let stars = text[at + 1..end].len() - text[at + 1..end].trim_start_matches('*').len();
        mark(removed, at..at + 1 + stars);
        at += 1 + stars;
    }
    let start = at;
    while at < end || (at == end && has_end_marker) {
        if starts_line(text, start, at) {
            let blanks = space_end(text, at, end);
            if bytes.get(blanks) == Some(&b'*') && blanks < end {
                let after = blanks + 1 + usize::from(blanks + 1 < end && bytes[blanks + 1] == b' ');
                mark(removed, at..after);
                at = after;
                continue;
            }
            if blanks == end && has_end_marker {
                mark(removed, at..end);
                has_end_marker = false;
                break;
            }
            if text[blanks..end].starts_with("\\Z") {
                mark(removed, at..blanks + 2);
                at = blanks + 2;
                continue;
            }
        }
        match text[at..end].chars().next() {
            Some(ch) => at += ch.len_utf8(),
            None => break,
        }
    }
    let mut back = end;
    if !has_end_marker {
        let is_retained = |at: usize| !removed[at];
        let tail = text[range.start..end].char_indices().rev().filter(|&(offset, _)| is_retained(range.start + offset));
        let tail_chars: Vec<(usize, char)> = tail.take(2).collect();
        if tail_chars.len() == 2 && tail_chars[0].1 == 'Z' && tail_chars[1].1 == '\\' {
            back = range.start + tail_chars[1].0;
            mark(removed, back..end);
        } else {
            return;
        }
    }
    while let Some(ch) = text[range.start..back].chars().next_back() {
        let from = back - ch.len_utf8();
        if !removed[from] && !is_space(ch) {
            break;
        }
        mark(removed, from..back);
        back = from;
    }
}

fn mark(removed: &mut [bool], range: Range<usize>) {
    removed[range].iter_mut().for_each(|byte| *byte = true);
}
