// SPDX-License-Identifier: MIT AND Apache-2.0
//! This module finds the inline tags of a JSDoc description, the label before a link, and the parts of a link.
//!
//! This file ports code of JSDoc (Apache License 2.0), and Tersely changed it.

use std::ops::Range;

use super::text::{ends_line, is_space, space_end, trim};

/// This struct is an inline tag, as byte ranges of its text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Inline {
    /// This runs from the `{` to the byte after the `}`.
    pub(super) whole: Range<usize>,
    pub(super) name: Range<usize>,
    /// This runs from the first byte after the blanks after the name to the `}`.
    /// When two or more blanks precede a `}` with no later `}`, this starts at the last blank.
    pub(super) body: Range<usize>,
}

/// These are the inline tags that JSDoc 4.0.5 reads itself, in the order in which `resolveLinks` in
/// `lib/jsdoc/util/templateHelper.js` searches them.
const READ: [&str; 4] = ["link", "linkcode", "linkplain", "tutorial"];

/// Reports whether `name` is the name of an inline tag that JSDoc 4.0.5 reads itself.
/// The flag `i` of JavaScript folds the case of ASCII letters only, as `eq_ignore_ascii_case` does.
pub(super) fn reads(name: &str) -> bool {
    READ.iter().any(|read| name.eq_ignore_ascii_case(read))
}

/// Returns the inline tags in `range` of `text` that no other tag of the range contains, in order.
///
/// `resolveLinks` searches one name at a time (`replaceInlineTags` in `lib/jsdoc/tag/inline.js`).
/// Each search treats the tags of the searches before it as replaced.
/// So the first `}` after a tag of an earlier name does not end a later one.
/// A tag of a later name that starts inside an earlier one is not a tag.
/// JSDoc searches no other name.
/// The site describes an inline tag with any name (`{@tag text}`), so a last search matches the other names.
/// It treats the tags found before as replaced too.
/// A tag that contains an earlier one is the outer tag here, and the reader reads its label again for the tags in it.
pub(super) fn inline_tags(text: &str, range: Range<usize>) -> Vec<Inline> {
    let mut all_tags: Vec<Inline> = Vec::new();
    for name in READ.into_iter().map(Some).chain([None]) {
        let claimed = outermost(&all_tags);
        all_tags.extend(scan(text, range.clone(), name, &claimed));
    }
    let claimed = outermost(&all_tags);
    let mut tags: Vec<Inline> = all_tags
        .into_iter()
        .filter(|tag| {
            claimed
                .binary_search_by_key(&tag.whole.start, |range| range.start)
                .is_ok_and(|index| claimed[index].end == tag.whole.end)
        })
        .collect();
    tags.sort_unstable_by_key(|tag| tag.whole.start);
    tags
}

/// Returns the ranges of `tags` that no other of them contains, in order.
fn outermost(tags: &[Inline]) -> Vec<Range<usize>> {
    let mut ranges: Vec<Range<usize>> = tags.iter().map(|tag| tag.whole.clone()).collect();
    ranges.sort_unstable_by_key(|range| (range.start, std::cmp::Reverse(range.end)));
    let mut outermost_ranges: Vec<Range<usize>> = Vec::new();
    for range in ranges {
        if outermost_ranges.last().is_none_or(|last| last.end <= range.start) {
            outermost_ranges.push(range);
        }
    }
    outermost_ranges
}

struct TagSearch<'a> {
    target_name: Option<&'a str>,
    claimed: &'a [Range<usize>],
}

/// Returns the tags of `range` that the search of one name finds, with the tags of the earlier searches in `claimed`.
/// `name` is the name that the search matches ignoring case, or `None` for the tags of a name that is not in `READ`.
/// `claimed` contains disjoint ranges in order.
///
/// JSDoc builds the search with `regExpFactory` in `lib/jsdoc/tag/inline.js`: `\{@name\s+((?:.|\n)+?)\}` with `i`.
/// So whitespace must follow the name, and the content contains at least one character.
/// The site asks for `\}` where the text of a tag contains a `}`.
/// So the first `}` after that character that no backslash precedes ends the tag.
/// The expression of JSDoc 4.0.5 has no escape and ends the tag at the first `}`.
/// The reader follows the site ([Block and inline tags](https://jsdoc.app/about-block-inline-tags)).
/// So `{@link}` and `{@inheritDoc}` are not tags and stay text.
/// `{@link  }` ends at a later `}`, or at its own `}` with the last space as the content when no later `}` follows.
/// A run of JSDoc 4.0.5 on such a text shows both.
/// The content can cross lines, but `.` matches no `\r`, U+2028 or U+2029.
/// A name contains no `}`, so `{@foo}` stays text and the name of a tag after it is its own.
fn scan(text: &str, range: Range<usize>, name: Option<&str>, claimed: &[Range<usize>]) -> Vec<Inline> {
    let mut tags = Vec::new();
    let mut at = range.start;
    let mut dead = 0;
    let search = TagSearch { target_name: name, claimed };
    while let Some(offset) = text[at..range.end].find("{@") {
        let start = at + offset;
        if let Some(inside) = containing(claimed, start) {
            at = inside.end;
            continue;
        }
        match inline_at(text, start, range.end, &search, &mut dead) {
            Some(tag) => {
                at = tag.whole.end;
                tags.push(tag);
            }
            None => at = start + 1,
        }
    }
    tags
}

fn containing(claimed: &[Range<usize>], at: usize) -> Option<&Range<usize>> {
    let index = claimed.partition_point(|range| range.end <= at);
    claimed.get(index).filter(|range| range.start <= at)
}

/// Returns the inline tag that starts at the `{` at the byte `start` of `text`, before the byte `end`.
/// `search` contains the name that the tag must have, or `None` for a name that JSDoc does not read.
/// It contains the ranges of the tags found before too.
/// `dead` is the byte offset before which no tag content finds a `}`.
/// A search that fails has read to that byte, and a later search that starts before it reads a part of the same bytes.
/// So a long run of `{@a ` with no `}` requires time that grows with the text.
/// The expression of JSDoc backtracks from each tag opener to the end.
fn inline_at(text: &str, start: usize, end: usize, search: &TagSearch<'_>, dead: &mut usize) -> Option<Inline> {
    let name_start = start + 2;
    let name_end =
        text[name_start..end].find(|ch: char| is_space(ch) || ch == '}').map_or(end, |offset| name_start + offset);
    if name_end == name_start || !text[name_end..end].starts_with(is_space) {
        return None;
    }
    let tag_name = &text[name_start..name_end];
    match search.target_name {
        Some(target_name) if !tag_name.eq_ignore_ascii_case(target_name) => return None,
        None if reads(tag_name) => return None,
        _ => {}
    }
    let blanks = space_end(text, name_end, end);
    if blanks < *dead {
        return None;
    }
    let mut close = None;
    let mut stop = end;
    let mut is_first = true;
    let mut next = search.claimed.partition_point(|range| range.end <= blanks);
    let mut at = blanks;
    while at < end {
        // JSDoc has replaced the tags of the earlier searches, so none of their bytes ends this tag.
        while next < search.claimed.len() && search.claimed[next].end <= at {
            next += 1;
        }
        if let Some(range) = search.claimed.get(next).filter(|range| range.start <= at) {
            at = range.end;
            is_first = false;
            continue;
        }
        let ch = text[at..end].chars().next()?;
        // The search stops at the first `\r`, U+2028 or U+2029, or at the end of the text, while skipping `\n`.
        if matches!(ch, '\r' | '\u{2028}' | '\u{2029}') {
            stop = if is_first { at + ch.len_utf8() } else { at };
            break;
        }
        if ch == '\\' && text[at + 1..end].starts_with('}') {
            at += 2;
        } else if ch == '}' && !is_first {
            close = Some(at);
            break;
        } else {
            at += ch.len_utf8();
        }
        is_first = false;
    }
    let mut body_start = blanks;
    // When no `}` follows a first character of the content, the expression returns a blank of `\s+` to the content.
    // Then the `}` right after two blanks or more ends the tag, and the last blank is the content.
    if close.is_none() {
        let last = text[..blanks].chars().next_back()?;
        body_start = blanks - last.len_utf8();
        let ends_at_brace = text[blanks..end].starts_with('}') && body_start > name_end;
        close = (ends_at_brace && !matches!(last, '\r' | '\u{2028}' | '\u{2029}')).then_some(blanks);
    }
    let Some(close) = close else {
        *dead = stop;
        return None;
    };
    Some(Inline { whole: start..close + 1, name: name_start..name_end, body: body_start..close })
}

/// Returns the ranges of the `\` in `range` of `text` that escape a `}` of an inline tag.
/// A backslash inside one of the tags `inside` belongs to that tag.
pub(super) fn escapes(text: &str, range: Range<usize>, inside: &[Inline]) -> Vec<Range<usize>> {
    let mut escape_ranges = Vec::new();
    let mut at = range.start;
    while let Some(offset) = text[at..range.end].find("\\}") {
        let start = at + offset;
        if let Some(tag) = inside.iter().find(|tag| tag.whole.contains(&start)) {
            at = tag.whole.end;
        } else {
            escape_ranges.push(start..start + 1);
            at = start + 2;
        }
    }
    escape_ranges
}

/// Returns the `[label]` that ends right at the inline tag at the byte `tag` of `text`, from `from` on.
///
/// `extractLeadingText` in `lib/jsdoc/util/templateHelper.js` matches `/\[(.+?)\]/g` from the start of the text.
/// A match ends at the first `]` after one character, and `.` crosses no line.
/// The matches do not overlap, so in `[a [b]{@link X}` the label is `a [b`, as the template of JSDoc 4.0.5 shows.
/// JSDoc matches in the text after it replaced each tag before with its link.
/// This matches from the end of the tag before, so a label never contains a tag.
pub(super) fn leading_label(text: &str, from: usize, tag: usize) -> Option<Range<usize>> {
    let mut at = from;
    while let Some(offset) = text[at..tag].find('[') {
        let open = at + offset;
        let mut chars = text[open + 1..].char_indices();
        let close = match chars.next() {
            Some((_, first)) if !ends_line(first) => chars
                .take_while(|&(_, ch)| !ends_line(ch))
                .find(|&(_, ch)| ch == ']')
                .map(|(offset, _)| open + 1 + offset),
            _ => None,
        };
        match close {
            Some(close) if close + 1 == tag => return Some(open..tag),
            Some(close) => at = close + 1,
            None => at = open + 1,
        }
        if at >= tag {
            break;
        }
    }
    None
}

/// This struct is the content of a link split into its target and its label, as byte ranges.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Link {
    pub(super) target: Range<usize>,
    pub(super) label: Option<Range<usize>>,
}

/// Returns the target and the label of the content `body` of `{@link}`, `{@linkcode}`, `{@linkplain}` or `{@tutorial}`.
/// This follows `splitLinkText` in `lib/jsdoc/util/templateHelper.js`.
/// The first `|` splits them, or, without one, the first blank.
/// Both lose their blanks at the ends, and an empty label is not a label.
pub(super) fn split_link(text: &str, body: Range<usize>) -> Link {
    let inner = &text[body.clone()];
    let split = inner.find('|').or_else(|| inner.find(is_space));
    match split {
        None => Link { target: body, label: None },
        Some(split) => {
            let at = body.start + split;
            let separator = text[at..].chars().next().map_or(1, char::len_utf8);
            let label = trim(text, at + separator..body.end);
            Link { target: trim(text, body.start..at), label: (!label.is_empty()).then_some(label) }
        }
    }
}
