// SPDX-License-Identifier: MIT
//! This module turns a source of prose into the units, the lists and the HTML spans that the rules read.
//! It also runs the rules of prose on them.
//!
//! Each format of a document implements `Format`.
//! A unit that a format makes holds no sentences yet: `read_segments` fills them.

mod check;
mod html;
pub(crate) mod markdown;
pub(crate) mod rst;
pub(crate) mod rules;
pub(crate) mod sentences;
mod source;

use crate::document::{Segment, View};

pub(crate) use crate::document::Scope;
pub(crate) use check::findings;
pub(crate) use rules::Rules;
pub(crate) use source::Source;

static MARKDOWN_COMMENT: markdown::Markdown = markdown::Markdown::comment();

/// A format turns a source into units with a scope.
/// The text of a unit has its code masked and one source place for each byte.
/// A format also gives the lists and the spans of HTML.
pub(crate) trait Format: Sync {
    /// Adds the prose of `source` to `view`.
    fn read(&self, source: &Source, view: &mut View);
}

/// Returns the format of the comments of source code, whose segments are Markdown without front matter.
pub(crate) fn comment_format() -> &'static dyn Format {
    &MARKDOWN_COMMENT
}

/// Reads `segments` with `format` and returns their view.
/// The units come in the order of their first source line.
/// The first unit of a segment that holds sentences takes the tag of that segment.
/// A unit that holds sentences gets them from `sentences`.
pub(crate) fn read_segments(format: &dyn Format, segments: &[Segment]) -> View {
    let mut view = View::default();
    for segment in segments {
        if segment.text().trim().is_empty() {
            continue;
        }
        let before = view.units.len();
        format.read(&Source::of(segment), &mut view);
        for unit in view.units[before..].iter_mut().filter(|unit| unit.holds_sentences()) {
            unit.sentences = sentences::sentences(&unit.text);
        }
        if let Some(unit) = view.units[before..].iter_mut().find(|unit| unit.holds_sentences()) {
            unit.tag = segment.tag;
        }
    }
    view.sort_units();
    view
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::{Span, markdown_segment};

    #[test]
    fn a_unit_that_holds_sentences_gets_them_and_a_heading_gets_none() {
        let view = read_segments(
            &markdown::Markdown::file(),
            &[markdown_segment(["# Title. More", "", "One. Two.", "", "- Item. Item."])],
        );
        let sentences: Vec<(Scope, Vec<Span>)> = view.units.iter().map(|u| (u.scope, u.sentences.clone())).collect();
        assert_eq!(
            sentences,
            [
                (Scope::Heading(1), Vec::new()),
                (Scope::Paragraph, vec![Span::new(0, 4), Span::new(5, 9)]),
                (Scope::ListItem, vec![Span::new(0, 5), Span::new(6, 11)]),
            ]
        );
    }
}
