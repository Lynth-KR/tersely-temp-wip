// SPDX-License-Identifier: MIT
//! This module finds the marker of an alert of GitHub, such as `[!NOTE]` in the first line of a block quote.
//!
//! The marker is not prose.
//! Other text after the marker on its line is prose.
//! `comrak` 1.4.0 with its extension `alerts` reads that text as the title of the alert.
//! The node of the alert has no position for that title.
//! So this module reads the marker from the first block of the block quote, and the extension remains disabled.

use ::comrak::nodes::{Node, NodeValue};

use super::lead::TextLines;

/// These are the types of an alert that GitHub defines.
/// GitHub ignores the case of these types.
const ALERT_TYPES: [&str; 5] = ["NOTE", "TIP", "IMPORTANT", "WARNING", "CAUTION"];

/// This enum is the marker of an alert at the start of a block quote.
#[derive(Clone, Copy, Debug)]
pub(super) enum AlertMarker {
    /// The first line of the block quote contains only the marker, with or without a `\` after it as a hard line break.
    /// `end` is the byte offset after the marker, after the blanks that follow it and after that `\`.
    Alone { end: usize },
    /// Other text follows the marker on its line.
    /// `end` is the byte offset after the marker and after the blanks that follow it.
    BeforeText { end: usize },
}

impl AlertMarker {
    /// Returns the marker that opens `node`, a paragraph or a heading, if `node` is the first block of a block quote.
    pub(super) fn of(node: Node<'_>, lines: &TextLines<'_>) -> Option<Self> {
        let is_first_in_quote = node.previous_sibling().is_none()
            && node.parent().is_some_and(|parent| matches!(parent.data.borrow().value, NodeValue::BlockQuote));
        if !is_first_in_quote {
            return None;
        }
        let range = lines.byte_range_of(node);
        let first_line = lines.source.text[range.clone()].split(['\n', '\r']).next().unwrap_or_default();
        let (marker, line_rest) = first_line.split_at(first_line.find(']')? + "]".len());
        let alert_type = marker.strip_prefix("[!")?.strip_suffix(']')?;
        if !ALERT_TYPES.iter().any(|known_type| known_type.eq_ignore_ascii_case(alert_type)) {
            return None;
        }
        // The brackets of `[!NOTE](url)` contain the text of a link, which is prose.
        // A format can resolve `[!NOTE]` itself as a link, but such a link ends with the marker.
        let marker_end = range.start + marker.len();
        let is_link_text = node.first_child().is_some_and(|child| {
            matches!(child.data.borrow().value, NodeValue::Link(_)) && lines.byte_range_of(child).end > marker_end
        });
        if is_link_text {
            return None;
        }
        let text_after_marker = line_rest.trim_start_matches([' ', '\t']);
        let line_end = range.start + first_line.len();
        Some(match text_after_marker {
            "" | "\\" => Self::Alone { end: line_end },
            _ => Self::BeforeText { end: line_end - text_after_marker.len() },
        })
    }

    /// Returns the byte offset after the marker, as each variant defines it.
    pub(super) fn end(self) -> usize {
        match self {
            Self::Alone { end } | Self::BeforeText { end } => end,
        }
    }
}
