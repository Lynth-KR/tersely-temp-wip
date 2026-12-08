// SPDX-License-Identifier: MIT
//! This module puts the blocks that Vale parsed on the text model, with the places of their bytes and the lists.

use std::collections::BTreeMap;
use std::num::NonZeroU32;
use std::sync::Arc;

use crate::document::{Place, ProseList, RawLine, Scope, Segment, Span, Unit, View, narrow, widen};

use super::protocol::{ProseBlock, ValeDoc};

/// Returns the source place of each byte of the text of `segment`, with no place for a line feed between two pieces.
fn doc_places_of(segment: &Segment) -> Vec<Option<Place>> {
    let mut found = Vec::new();
    for (index, piece) in segment.pieces.iter().enumerate() {
        for offset in 0..piece.text.len() {
            let col = piece.columns.get(offset).copied().flatten();
            found.push(NonZeroU32::new(narrow(piece.line)).zip(col).map(|(line, c)| Place::new(line, c)));
        }
        if index + 1 < segment.pieces.len() {
            found.push(None);
        }
    }
    found
}

/// Builds a `Unit` from one prose block, and the text of the block moves into the unit.
/// The source places of its bytes come from `doc_places`.
///
/// Vale gives each position as a byte offset in the text of the block or in the document, so no offset changes unit.
fn unit_of(block: ProseBlock, doc_text: &str, doc_places: &[Option<Place>]) -> Unit {
    let len = block.text.len();
    let mut places: Vec<Option<Place>> = vec![None; len];
    let mut sources: Vec<Option<usize>> = vec![None; len];

    for run in &block.map {
        for step in 0..run.len {
            let (byte, doc_byte) = (run.at + step, run.src + step);
            if byte < len && doc_byte < doc_places.len() {
                places[byte] = doc_places[doc_byte];
                sources[byte] = Some(doc_byte);
            }
        }
    }

    place_code(&block.text, &mut places, &sources, doc_text, doc_places);
    fill_masks(&block.text, &mut places);

    let sentences = block.sentences.iter().map(|&[start, end]| Span::new(start.min(len), end.min(len))).collect();
    let bare = block.scope.strip_suffix(".md").unwrap_or(&block.scope);
    let scope = match bare {
        "text" => Scope::Paragraph,
        "text.list" => Scope::ListItem,
        "text.blockquote" => Scope::Quote,
        _ => Scope::FrontMatter,
    };
    Unit::new(scope, block.text, places, sentences)
}

fn closing_of(ch: u8) -> Option<u8> {
    match ch {
        b'`' => Some(b'`'),
        b'<' => Some(b'>'),
        _ => None,
    }
}

// `fill_masks` counts a mask back from the next placed character.
// So a mask after a line break takes its place from the document here.
fn place_code(
    text: &str,
    places: &mut [Option<Place>],
    sources: &[Option<usize>],
    doc_text: &str,
    doc_places: &[Option<Place>],
) {
    let bytes = text.as_bytes();
    let doc = doc_text.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] != b'*' {
            i += 1;
            continue;
        }
        let run_start = i;
        while i < bytes.len() && bytes[i] == b'*' {
            i += 1;
        }
        let count = i - run_start;
        if places[run_start..i].iter().any(Option::is_some) {
            continue;
        }
        let Some(before) = sources[..run_start].iter().rev().flatten().next().copied() else {
            continue;
        };
        let high = sources[i..].iter().flatten().next().copied().unwrap_or(doc.len());
        let mut start = before + 1;
        while start < high
            && let Some(ch) = doc_text.get(start..).and_then(|rest| rest.chars().next())
            && ch.is_whitespace()
        {
            start += ch.len_utf8();
        }
        if !doc[before + 1..start].contains(&b'\n') {
            continue;
        }
        let skip = if let Some(opening) = doc.get(start).copied()
            && let Some(close) = closing_of(opening)
        {
            let width = doc[start..high].iter().take_while(|&&c| c == opening).count();
            (1..=width)
                .rev()
                .find(|&s| {
                    start + 2 * s + count <= doc.len()
                        && doc[start + s + count..start + 2 * s + count].iter().all(|&c| c == close)
                })
                .unwrap_or(0)
        } else {
            0
        };
        if start + skip + count > high {
            continue;
        }
        for step in 0..count {
            places[run_start + step] = doc_places[start + skip + step];
        }
    }
}

/// Gives a place to the bytes of `text` that have none, such as the mask of inline code.
/// A masked character takes the offset one byte after the place before it.
/// Every byte of a masked character holds the place of that character.
fn fill_masks(text: &str, places: &mut [Option<Place>]) {
    let bytes = text.as_bytes();
    let width_before =
        |at: usize| narrow(text.get(..at).and_then(|head| head.chars().next_back()).map_or(1, char::len_utf8));
    let mut index = 0usize;
    while index < bytes.len() {
        if places[index].is_some() || bytes[index] == b'\n' {
            index += 1;
            continue;
        }
        let mut end = index;
        while end < bytes.len() && places[end].is_none() && bytes[end] != b'\n' {
            end += 1;
        }
        let mut start = index;
        let mut stop = end;
        while start < stop && bytes[start] == b' ' && start > 0 {
            if let Some(prev) = places[start - 1] {
                places[start] = Some(Place::new(prev.line, prev.offset + width_before(start)));
                start += 1;
            } else {
                break;
            }
        }
        while stop > start && bytes[stop - 1] == b' ' && stop < bytes.len() {
            if let Some(following) = places[stop] {
                places[stop - 1] = Some(Place::new(following.line, following.offset.saturating_sub(1)));
                stop -= 1;
            } else {
                break;
            }
        }
        let before = if start > 0 { places[start - 1] } else { None };
        let after = if stop < bytes.len() { places[stop] } else { None };
        let masked = text.get(start..stop).unwrap_or_default();
        let count = narrow(masked.chars().count());
        // Each masked character advances the offset by one byte, whatever its width.
        let target = match (before, after) {
            (Some(b), Some(a)) if b.line == a.line => {
                let after_before = b.offset + width_before(start);
                let gap = a.offset.saturating_sub(after_before);
                Some((b.line, after_before + gap.saturating_sub(count) / 2, 0))
            }
            (_, Some(a)) => Some((a.line, a.offset, 1 + count)),
            (Some(b), None) => Some((b.line, b.offset + width_before(start) + 1, 0)),
            (None, None) => None,
        };
        if let Some((line, base, shift)) = target {
            for (step, (at, ch)) in masked.char_indices().enumerate() {
                let offset = (base + narrow(step)).saturating_sub(shift);
                places[start + at..start + at + ch.len_utf8()].fill(Some(Place::new(line, offset)));
            }
        }
        index = end;
    }
}

/// Adds what Vale parsed from `segment` to `view`, and takes the blocks of `read`.
pub(super) fn view_of(segment: &Segment, read: ValeDoc, view: &mut View) {
    let text = segment.text();
    let doc_places = doc_places_of(segment);
    let mut raw = BTreeMap::new();
    for piece in &segment.pieces {
        let first_col = piece.columns.iter().flatten().next().copied().unwrap_or(0);
        raw.insert(piece.line, RawLine { text: piece.text.clone(), first_offset: widen(first_col) });
    }

    let mut units: Vec<Unit> = read.blocks.into_iter().map(|block| unit_of(block, &text, &doc_places)).collect();
    let raw = Arc::new(raw);
    let first_idx = units.iter().position(Unit::holds_sentences);
    for (idx, unit) in units.iter_mut().enumerate() {
        unit.raw = Arc::clone(&raw);
        if Some(idx) == first_idx {
            unit.tag = segment.tag;
        }
    }

    let base = view.units.len();
    for found in read.lists {
        let lead = found.lead.filter(|&idx| idx < units.len()).map(|idx| base + idx);
        let items: Vec<usize> =
            found.items.into_iter().filter(|&idx| idx < units.len()).map(|idx| base + idx).collect();
        view.lists.push(ProseList { lead, items });
    }
    view.units.extend(units);

    let html_of = |start: usize, end: usize| {
        let first = text.floor_char_boundary(start);
        let last = text.floor_char_boundary(end).max(first);
        let line = doc_places[first..last].iter().flatten().next()?.line();
        Some((line, text[first..last].to_string()))
    };
    for &[start, end] in &read.html {
        if let Some((line, slice)) = html_of(start, end) {
            view.html.insert(line, slice);
        }
    }
    for &[start, end] in &read.inline_html {
        if let Some((line, slice)) = html_of(start, end) {
            view.inline_html.entry(line).or_default().push(slice);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::markdown_segment;
    use crate::document::narrow;
    use crate::vale::protocol::MapRun;

    #[test]
    fn a_unit_holds_one_place_for_each_byte_of_a_non_ascii_text() {
        let segment = markdown_segment(["\u{e9}\u{20ac} caf\u{e9} `\u{1f600}` end."]);
        let text = segment.text();
        let block = ProseBlock {
            scope: "text".to_string(),
            text: text.clone(),
            map: vec![MapRun { at: 0, src: 0, len: text.len() }],
            sentences: vec![[0, text.len()]],
        };
        let read = ValeDoc { blocks: vec![block], ..ValeDoc::default() };
        let mut view = View::default();
        view_of(&segment, read, &mut view);
        let unit = &view.units[0];
        assert_eq!(unit.places().len(), unit.text.len());
        assert_eq!(unit.sentences, [Span::new(0, text.len())]);
        for (at, ch) in unit.text.char_indices() {
            let bytes = &unit.places()[at..at + ch.len_utf8()];
            assert!(bytes.iter().all(|place| *place == bytes[0]), "{ch:?}: {bytes:?}");
        }
        let end = text.find("end").unwrap_or_default();
        assert_eq!(unit.place(end), Some(Place::on(1, narrow(end))));
    }
}
