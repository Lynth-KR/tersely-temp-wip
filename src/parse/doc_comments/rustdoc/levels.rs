// SPDX-License-Identifier: MIT
//! This module counts the levels of lists and block quotes of a rustdoc comment, before the reader reads its blocks.
//! It reads the same events as the reader, because two versions of `pulldown-cmark` can nest a text differently.

use pulldown_cmark_0113::{Event, Tag, TagEnd};

use super::markdown;
use crate::parse::markdown::levels::{NestingState, markdown_html_overflow_in};
use crate::parse::nesting::MAX_LEVELS;
use crate::text::position::ByteOffset;

/// This marker type names the text of an HTML block without the markers of its containers.
struct HtmlLiteral;

/// This struct pairs the starting offset of a line in an accumulated HTML literal with its offset in the source text.
#[derive(Clone, Copy)]
struct HtmlLineStart {
    literal_offset: ByteOffset<HtmlLiteral>,
    source_offset: usize,
}

/// This struct buffers the lines of an HTML block of Markdown, with the source offset of each line.
#[derive(Default)]
struct HtmlBlock {
    literal: String,
    line_starts: Vec<HtmlLineStart>,
}

impl HtmlBlock {
    /// Returns the byte of the source text for the byte `offset` of the literal.
    fn source_offset_of(&self, offset: ByteOffset<HtmlLiteral>) -> usize {
        let line_start = self
            .line_starts
            .iter()
            .rev()
            .find(|entry| entry.literal_offset <= offset)
            .copied()
            .unwrap_or(HtmlLineStart { literal_offset: ByteOffset::ZERO, source_offset: 0 });
        line_start.source_offset + (offset - line_start.literal_offset)
    }
}

/// Returns the byte of `text` where the first level past `MAX_LEVELS` opens, or `None` when the text nests no deeper.
///
/// A level is a list or a block quote of Markdown, and an HTML `blockquote`, `ul`, `ol` or `dl`.
/// The count stops at the opener of that level, so its time grows with the text, however deep the text nests.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "the enum belongs to the pinned pulldown-cmark, so a new variant arrives only with a deliberate update"
)]
pub(super) fn overflow_offset(text: &str) -> Option<usize> {
    let mut state = NestingState::default();
    let mut open_html_block: Option<HtmlBlock> = None;
    for (event, range) in markdown::events(text) {
        match event {
            Event::Start(Tag::BlockQuote(_) | Tag::List(_)) => {
                state.depth_outside_html += 1;
                if state.total() > MAX_LEVELS {
                    // The range of a list after a task mark starts at the blank before the list marker.
                    let blank_len = text[range.clone()].len() - text[range.clone()].trim_start().len();
                    return Some(range.start + blank_len);
                }
            }
            Event::End(TagEnd::BlockQuote | TagEnd::List(_)) => {
                state.depth_outside_html = state.depth_outside_html.saturating_sub(1);
            }
            // The parser produces each line of an HTML block as an event of its own.
            // The reader reads the lines of the block as one text, so the count reads them together too.
            // Otherwise a tag inside an HTML comment that spans two lines counts as a level.
            Event::Start(Tag::HtmlBlock) => open_html_block = Some(HtmlBlock::default()),
            Event::End(TagEnd::HtmlBlock) => {
                let block = open_html_block.take().unwrap_or_default();
                let overflow = markdown_html_overflow_in(&mut state, &block.literal, |offset| {
                    block.source_offset_of(ByteOffset::new(offset))
                });
                if overflow.is_some() {
                    return overflow;
                }
            }
            Event::Html(literal) | Event::InlineHtml(literal) => {
                if let Some(block) = &mut open_html_block {
                    block.line_starts.push(HtmlLineStart {
                        literal_offset: ByteOffset::new(block.literal.len()),
                        source_offset: range.start,
                    });
                    block.literal.push_str(&literal);
                } else {
                    let overflow = markdown_html_overflow_in(&mut state, &literal, |offset| range.start + offset);
                    if overflow.is_some() {
                        return overflow;
                    }
                }
            }
            _ => {}
        }
    }
    None
}
