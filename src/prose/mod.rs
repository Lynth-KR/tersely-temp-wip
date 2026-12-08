// SPDX-License-Identifier: MIT
//! This module turns a source of prose into the units, the lists and the HTML spans that the rules read.
//!
//! Each format of a document implements `Format`.
//! A unit that a format makes holds no sentences yet: the reader of sentences fills them.

pub(crate) mod markdown;
pub(crate) mod rst;
pub(crate) mod rules;
mod scope;
pub(crate) mod sentences;
mod source;

use crate::document::{Segment, View};

pub(crate) use scope::Scope;
pub(crate) use source::Source;

/// A format turns a source into units with a scope.
/// The text of a unit has its code masked and one source place for each byte.
/// A format also gives the lists and the spans of HTML.
pub(crate) trait Format {
    /// Adds the prose of `source` to `view`.
    fn read(&self, source: &Source, view: &mut View);
}

/// Reads `segments` with `format` and returns their view.
/// The units come in the order of their first source line.
/// The first unit of a segment that holds sentences takes the tag of that segment.
pub(crate) fn read_segments(format: &dyn Format, segments: &[Segment]) -> View {
    let mut view = View::default();
    for segment in segments {
        if segment.text().trim().is_empty() {
            continue;
        }
        let before = view.units.len();
        format.read(&Source::of(segment), &mut view);
        if let Some(unit) = view.units[before..].iter_mut().find(|unit| unit.holds_sentences()) {
            unit.tag = segment.tag;
        }
    }
    view.sort_units();
    view
}
