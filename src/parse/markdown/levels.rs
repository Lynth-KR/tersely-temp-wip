// SPDX-License-Identifier: MIT
//! This module counts the levels of lists and block quotes of a Markdown text, and those of its HTML.
//!
//! The converter of GFM and the reader of DocC count the levels of their trees of `comrak` with `gfm_overflow_offset`.
//! A reader that reads HTML with no Markdown around it calls `html_overflow_offset`.
//! The reader of rustdoc counts the levels with its own parser in `rustdoc/levels.rs`.
//! It uses `NestingState` and `markdown_html_overflow_in` for the count.

use ::comrak::nodes::Node;
use html5gum::{DefaultEmitter, Token, Tokenizer};

use super::html;
use super::lead::TextLines;
use crate::parse::nesting::MAX_LEVELS;

/// These HTML elements nest a level.
/// No other element counts: an unclosed `<p>` stays open, so a long run of paragraphs is not nesting.
const NESTING_ELEMENTS: [&str; 4] = ["blockquote", "ul", "ol", "dl"];

/// This struct tracks the nesting levels that are open at one place of the text.
#[derive(Default)]
pub(crate) struct NestingState {
    /// This is the number of the lists and block quotes of Markdown that are open, and of the levels around the text.
    pub(crate) depth_outside_html: usize,
    /// These are the HTML elements that are open.
    elements: Vec<&'static str>,
}

impl NestingState {
    pub(crate) fn total(&self) -> usize {
        self.depth_outside_html + self.elements.len()
    }

    /// Closes the last level of `kind` in `open_elements` with all the levels that it contains.
    fn close(open_elements: &mut Vec<&'static str>, kind: &str) {
        if let Some(index) = open_elements.iter().rposition(|level| *level == kind) {
            open_elements.truncate(index);
        }
    }
}

enum WalkStep<'a> {
    Enter(::comrak::nodes::Node<'a>),
    LeaveContainer,
}

/// Returns the byte of the text where the first level past `MAX_LEVELS` opens, or `None`.
/// `root` is the tree of the text of `lines`.
/// `outer_depth` is the number of levels around the text.
/// A level is a list, a block quote, or an HTML `blockquote`, `ul`, `ol` or `dl`.
/// The walk maintains its own stack, so a deep text uses no stack of the process.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "the enum belongs to the pinned comrak, so a new variant arrives only with a deliberate update"
)]
pub(crate) fn gfm_overflow_offset(root: Node<'_>, lines: &TextLines<'_>, outer_depth: usize) -> Option<usize> {
    let text = &lines.source.text;
    let mut state = NestingState { depth_outside_html: outer_depth, ..NestingState::default() };
    let mut stack = vec![WalkStep::Enter(root)];
    while let Some(step) = stack.pop() {
        let node = match step {
            WalkStep::LeaveContainer => {
                state.depth_outside_html = state.depth_outside_html.saturating_sub(1);
                continue;
            }
            WalkStep::Enter(node) => node,
        };
        let value = node.data.borrow().value.clone();
        let is_container =
            matches!(value, ::comrak::nodes::NodeValue::BlockQuote | ::comrak::nodes::NodeValue::List(_));
        let start = lines.byte_range_of(node).start;
        // comrak reads the rest of a line where it opens no list as paragraph text, or leaves the last container empty.
        // So the markers that open such a line count as the levels that comrak refused.
        // comrak removes a link definition, so the line after one looks like the first line of the paragraph.
        // In 100 block quotes, `2. x` on that line counts as a refused list, although it cannot interrupt a paragraph.
        let refused_marker_offset = |state: &NestingState, container: Node<'_>, counted: usize| {
            if !refuses_lists(container) {
                return None;
            }
            let line = text[start..].lines().next().unwrap_or_default();
            let markers = block_openers(line);
            markers.get(MAX_LEVELS.saturating_sub(state.total()) + counted).map(|&offset| start + offset)
        };
        match value {
            _ if is_container => {
                state.depth_outside_html += 1;
                if state.total() > MAX_LEVELS {
                    return Some(start);
                }
                if node.first_child().is_none()
                    && let Some(offset) = refused_marker_offset(&state, node, 1)
                {
                    return Some(offset);
                }
                stack.push(WalkStep::LeaveContainer);
            }
            ::comrak::nodes::NodeValue::Item(_) | ::comrak::nodes::NodeValue::TaskItem(_)
                if node.first_child().is_none() =>
            {
                if let Some(offset) = refused_marker_offset(&state, node, 1) {
                    return Some(offset);
                }
            }
            ::comrak::nodes::NodeValue::Paragraph => {
                if let Some(container) = node.parent()
                    && let Some(offset) = refused_marker_offset(&state, container, 0)
                {
                    return Some(offset);
                }
            }
            ::comrak::nodes::NodeValue::HtmlBlock(block) => {
                let offsets = lines.html_block_offsets(node, &block.literal);
                // A tag starts with a `<`, and only a blank or a line feed of the literal can originate from no byte.
                let source_offset = |offset: usize| offsets.get(offset).copied().flatten().unwrap_or(start);
                if let Some(offset) = markdown_html_overflow_in(&mut state, &block.literal, source_offset) {
                    return Some(offset);
                }
            }
            ::comrak::nodes::NodeValue::HtmlInline(literal) => {
                if let Some(offset) = markdown_html_overflow_in(&mut state, &literal, |offset| start + offset) {
                    return Some(offset.min(text.len()));
                }
            }
            _ => {}
        }
        let children: Vec<_> = node.children().collect();
        stack.extend(children.into_iter().rev().map(WalkStep::Enter));
    }
    None
}

/// Reports whether `comrak` 1.4.0 opens no list in `container`, because more than 100 nodes enclose the list
/// (`nesting_fits` in `parser/mod.rs`).
/// A list contains an item too, so about 50 lists reach that limit.
/// Block quotes nest without a limit.
fn refuses_lists(container: Node<'_>) -> bool {
    container.ancestors().nth(100).is_some()
}

/// Returns the byte of each marker of a list or of a block quote that opens `line`, one after the other.
/// A marker is `>`, a bullet or a number with `.` or `)`, and a blank follows a bullet or a number.
fn block_openers(line: &str) -> Vec<usize> {
    let mut openers = Vec::new();
    let bytes = line.as_bytes();
    let mut cursor = 0;
    loop {
        let mut start = cursor;
        // comrak 1.4.0 reads a marker after at most three spaces, because four spaces start code (`CODE_INDENT`).
        while start < bytes.len() && bytes[start] == b' ' && start - cursor < 3 {
            start += 1;
        }
        let Some(&first_byte) = bytes.get(start) else {
            return openers;
        };
        let is_blank_at = |offset: usize| matches!(bytes.get(offset), Some(b' ' | b'\t'));
        let end = if first_byte == b'>' || matches!(first_byte, b'-' | b'+' | b'*') && is_blank_at(start + 1) {
            start + 1
        } else if first_byte.is_ascii_digit() {
            let digits = bytes[start..].iter().take_while(|byte| byte.is_ascii_digit()).count();
            // `parse_list_marker` of comrak 1.4.0 reads at most nine digits as the number of a list marker.
            if digits <= 9 && matches!(bytes.get(start + digits), Some(b'.' | b')')) && is_blank_at(start + digits + 1)
            {
                start + digits + 1
            } else {
                return openers;
            }
        } else {
            return openers;
        };
        openers.push(start);
        cursor = end;
        if bytes.get(cursor) == Some(&b' ') {
            cursor += 1;
        }
    }
}

/// Returns the byte of the HTML `text` where the first level past `MAX_LEVELS` opens, or `None`.
/// A level is a `blockquote`, a `ul`, an `ol` or a `dl`.
/// `outer_depth` counts the levels that contain the text, such as Markdown lists and block quotes around an HTML block.
/// A reader that reads HTML with no Markdown around it passes 0.
/// Such a reader passes the whole text to `html::parse_blocks`, so the count reads the whole text too.
pub(crate) fn html_overflow_offset(text: &str, outer_depth: usize) -> Option<usize> {
    html_overflow_in(&mut NestingState { depth_outside_html: outer_depth, ..NestingState::default() }, text, |offset| {
        offset
    })
}

/// Reads the tags of `literal`, an HTML block or inline HTML of Markdown, as `html_overflow_in` does.
/// A processing instruction, a declaration and CDATA contain no tag, but the tokenizer ends each at its first `>`.
/// So if one of them opens `literal`, the function reads only the text after it.
pub(crate) fn markdown_html_overflow_in(
    state: &mut NestingState,
    literal: &str,
    source_offset: impl Fn(usize) -> usize,
) -> Option<usize> {
    let text_start = html::text_start(literal);
    html_overflow_in(state, &literal[text_start..], |offset| source_offset(text_start + offset))
}

/// Reads the tags of the HTML `literal`, and returns the byte of the start tag that passes `MAX_LEVELS`.
/// `source_offset` maps a byte of the literal to a byte of the text.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "the enum belongs to the pinned html5gum, so a new variant arrives only with a deliberate update"
)]
fn html_overflow_in(state: &mut NestingState, literal: &str, source_offset: impl Fn(usize) -> usize) -> Option<usize> {
    if literal.is_empty() {
        return None;
    }
    let mut emitter = DefaultEmitter::<usize>::new_with_span();
    // No tree builder switches the tokenizer to raw text, so the tokenizer switches on its own, as `markdown/html.rs`
    // reads it.
    emitter.naively_switch_states(true);
    for token in Tokenizer::new_with_emitter(literal, emitter).flatten() {
        match token {
            Token::StartTag(tag) if !tag.self_closing => {
                let name = String::from_utf8_lossy(&tag.name);
                if let Some(element) = NESTING_ELEMENTS.iter().find(|element| **element == name) {
                    state.elements.push(element);
                    if state.total() > MAX_LEVELS {
                        return Some(source_offset(tag.span.start));
                    }
                }
            }
            Token::EndTag(tag) => NestingState::close(&mut state.elements, &String::from_utf8_lossy(&tag.name)),
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::markdown::Source;

    /// Returns the byte of `text` where the first level past the limit opens, as `comrak` reads it without extensions.
    fn overflow_offset(text: &str, outer_depth: usize) -> Option<usize> {
        let arena = ::comrak::Arena::new();
        let root = ::comrak::parse_document(&arena, text, &::comrak::Options::default());
        let source = Source { text: text.to_string(), places: Vec::new() };
        let line_starts = super::super::commonmark_line_starts(text);
        gfm_overflow_offset(root, &TextLines { source: &source, line_starts: &line_starts }, outer_depth)
    }

    #[test]
    fn a_marker_that_opens_no_list_is_no_level() {
        let quotes = |levels: usize| "> ".repeat(levels);
        // `comrak` removes the link definition, so the paragraph starts with `2. `, which cannot interrupt a paragraph.
        let text = format!("{0}[a]: /u\n{0}2. x", quotes(50));
        assert_eq!(overflow_offset(&text, 50), None);
        // `comrak` refuses the list after 50 lists.
        let text = "1. ".repeat(101);
        assert_eq!(overflow_offset(&text, 0), Some(300));
    }

    #[test]
    fn the_opener_past_the_limit_in_an_html_block_is_its_byte_in_the_text() {
        // The literal of the HTML block lacks the prefix of the container on each line.
        // A tab that the container consumes in part becomes spaces in the literal.
        // Each case opens a container and 100 `<ul>`, so the last `<ul>` opens level 101.
        for (first, line) in [("> <ul>", "> <ul>"), ("> <ul>", ">\t<ul>"), ("- <ul>", "  <ul>"), ("- <ul>", "\t<ul>")] {
            let text = format!("{first}\n{}", format!("{line}\n").repeat(99));
            assert_eq!(overflow_offset(&text, 0), text.rfind('<'), "{line:?}");
        }
    }

    #[test]
    fn a_tag_in_a_processing_instruction_or_in_cdata_opens_no_level() {
        let tags = "<ul>".repeat(101);
        assert_eq!(overflow_offset(&format!("<?x > {tags}?> Text."), 0), None);
        assert_eq!(overflow_offset(&format!("<?x ?>{tags}Text."), 0), Some(6 + 100 * 4));
        assert_eq!(overflow_offset(&format!("A text <![CDATA[ > {tags} ]]> Text."), 0), None);
    }
}
