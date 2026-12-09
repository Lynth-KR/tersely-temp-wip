// SPDX-License-Identifier: MIT
//! A source is the text that a format reads, with the source place of each byte.

use std::collections::BTreeMap;
use std::num::NonZeroU32;
use std::sync::Arc;

use crate::extract::document::{Place, RawLine, Segment, narrow, widen};

/// A source is a text with one source place for each byte.
/// A byte that has no place in the file, such as a line feed between two lines, has `None`.
#[derive(Clone, Debug)]
pub(crate) struct Source {
    pub(crate) text: String,
    pub(crate) places: Vec<Option<Place>>,
    /// The source lines of the text, which the units of the source share.
    pub(crate) raw: Arc<BTreeMap<usize, RawLine>>,
}

impl Source {
    /// Returns the source of `segment`: its lines joined by line feeds.
    pub(crate) fn of(segment: &Segment) -> Self {
        let mut places = Vec::new();
        let mut raw = BTreeMap::new();
        for (index, piece) in segment.pieces.iter().enumerate() {
            let line = NonZeroU32::new(narrow(piece.line));
            for offset in 0..piece.text.len() {
                let column = piece.columns.get(offset).copied().flatten();
                places.push(line.zip(column).map(|(line, column)| Place::new(line, column)));
            }
            if index + 1 < segment.pieces.len() {
                places.push(None);
            }
            let first = piece.columns.iter().flatten().next().copied().unwrap_or(0);
            raw.insert(piece.line, RawLine { text: piece.text.clone(), first_offset: widen(first) });
        }
        Self { text: segment.text(), places, raw: Arc::new(raw) }
    }

    /// Returns the place of the byte `at`.
    pub(crate) fn place(&self, at: usize) -> Option<Place> {
        self.places.get(at).copied().flatten()
    }

    /// Returns the line of the first byte from `at` that has a place.
    pub(crate) fn line_from(&self, at: usize) -> Option<usize> {
        self.places.get(at..)?.iter().flatten().next().map(|place| place.line())
    }
}
