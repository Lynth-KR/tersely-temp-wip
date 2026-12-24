// SPDX-License-Identifier: MIT AND Apache-2.0 AND BSD-2-Clause
//! This module reads the two parts of the wiki syntax that Scaladoc 3.10.1 adds to Markdown.
//! These are the code block `{{{ }}}` and the link `[[...]]`.
//!
//! `comrak` reads neither, so the reader rewrites both before `comrak` reads the text.
//! A block `{{{ }}}` becomes a fenced block of tildes, which `comrak` reads as code.
//! A link becomes one placeholder.
//! After `comrak` reads the text, `restore` returns the bytes of the link by the place of the placeholder.
//!
//! This file ports code of Scaladoc (Apache License 2.0) and of flexmark-java (BSD 2-Clause License).
//! Tersely changed it.

use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::LazyLock;

use regex::Regex;

use super::copy_source;
use crate::parse::ir::blocks::{Kind, Run, mark_literal};
use crate::parse::ir::map::Place;
use crate::parse::markdown::placeholder::{fill_placeholders, push_placeholder};
use crate::parse::markdown::{Source, gfm};

/// This is what a placeholder replaces.
pub(super) enum Fill {
    /// This contains the bytes of a variable of a macro.
    Variable(Source),
    /// This contains a link `[[...]]`, with all its bytes, its target, and its text when it has one.
    /// The bytes of each variable are already in these runs, because a link can have the place of its first variable.
    Link { whole: Vec<Run>, target: Vec<Run>, text: Option<Vec<Run>> },
}

/// This struct contains the line range and leading indent byte length of a wiki code-block opener.
struct FenceOpener {
    line_range: Range<usize>,
    indent_len: usize,
}

struct LineIndent {
    columns: usize,
    byte_len: usize,
}

struct SplitWikiLink {
    target: Source,
    text: Option<Source>,
}

/// This matches an autolink or a tag of raw HTML of CommonMark at the start of the text.
/// Inside them, a `[[` opens no link.
static HTML_OR_AUTOLINK: LazyLock<Regex> = LazyLock::new(|| {
    let attribute =
        r#"(?:[ \t\n]+[A-Za-z_:][A-Za-z0-9_.:-]*(?:[ \t\n]*=[ \t\n]*(?:[^ \t\n"'=<>`]+|'[^']*'|"[^"]*"))?)"#;
    crate::compile_regex(&format!(
        concat!(
            r"\A(?:<[A-Za-z][A-Za-z0-9+.-]{{1,31}}:[^\x00-\x20<>]*>",
            r"|<[A-Za-z0-9.!#$%&'*+/=?^_`{{|}}~-]+@[A-Za-z0-9](?:[A-Za-z0-9-]{{0,61}}[A-Za-z0-9])?",
            r"(?:\.[A-Za-z0-9](?:[A-Za-z0-9-]{{0,61}}[A-Za-z0-9])?)*>",
            r"|<[A-Za-z][A-Za-z0-9-]*{attribute}*[ \t\n]*/?>",
            r"|</[A-Za-z][A-Za-z0-9-]*[ \t\n]*>",
            r"|<!-->|<!--->|<!--(?s:.)*?-->",
            r"|<\?(?s:.)*?\?>",
            r"|<![A-Za-z][^>]*>",
            r"|<!\[CDATA\[(?s:.)*?\]\]>)"
        ),
        attribute = attribute
    ))
});

/// Returns `text` with each block `{{{ }}}` as a fenced block of tildes and each link as a placeholder.
/// It records the fill of each placeholder by its place.
/// A link is only in the inline text of a paragraph or a heading, as `comrak` reads the blocks.
/// The placeholders change no block, because a link `[[...]]` starts no block and its label defines no reference.
pub(super) fn rewrite(text: &Source, fills: &mut BTreeMap<Place, Fill>) -> Source {
    let text = code_blocks(text);
    let mut rewritten = Source::default();
    let mut at = 0;
    for region in gfm::inline_ranges(&text.text, &super::MARKDOWN) {
        copy_source(&text, at..region.start, &mut rewritten);
        links(&text, region.clone(), &mut rewritten, fills);
        at = region.end;
    }
    copy_source(&text, at..text.text.len(), &mut rewritten);
    rewritten
}

/// Returns `text` with each block `{{{ }}}` as a fenced block of tildes.
///
/// `WikiCodeBlockParser` opens a block at a line whose `{{{` has an indent below four columns.
/// The rest of that line is the info string, and a line of `}}}` alone with an indent up to three columns closes it.
/// The pre-parser places each `{{{` outside a code block at the start of a line of its own.
/// So the reader looks for the markers only at the start of a line, not after the marker of a list or a block quote.
/// A `{{{` in a code block or an HTML block opens no block, and `comrak` determines these blocks.
/// The lines of a block `{{{ }}}` are code, which `comrak` reads as Markdown before the conversion.
/// So the reader converts one block, reads the blocks again, and then looks for the next `{{{`.
/// A fence of tildes longer than any run of tildes in the text contains the same lines as code.
/// It closes no other fence.
fn code_blocks(text: &Source) -> Source {
    let longest = text.text.split(|ch| ch != '~').map(str::len).max().unwrap_or(0);
    let fence = "~".repeat(longest.max(2) + 1);
    let mut text = text.clone();
    let mut from = 0;
    while let Some(open) = fence_opener(&text, from) {
        let close = line_spans(&text.text, open.line_range.end).find_map(|line| {
            let indent = indent_of(&text.text[line.clone()]);
            (indent.columns <= 3 && text.text[line.start + indent.byte_len..line.end] == *"}}}")
                .then_some(line.start + indent.byte_len)
        });
        let mut rewritten = Source::default();
        let mut at = 0;
        for marker in std::iter::once(open.line_range.start + open.indent_len).chain(close) {
            copy_source(&text, at..marker, &mut rewritten);
            rewritten.text.push_str(&fence);
            rewritten.places.extend(std::iter::repeat_n(None, fence.len()));
            at = marker + 3;
        }
        copy_source(&text, at..text.text.len(), &mut rewritten);
        from = close.map_or(rewritten.text.len(), |close| close + 2 * (fence.len() - 3) + 3);
        text = rewritten;
    }
    text
}

/// Returns the line of `text` at or after the byte `from` that opens a block `{{{ }}}`, and the bytes of its indent.
fn fence_opener(text: &Source, from: usize) -> Option<FenceOpener> {
    let literal = gfm::literal_block_ranges(&text.text, &super::MARKDOWN);
    line_spans(&text.text, from).find_map(|line_range| {
        let indent = indent_of(&text.text[line_range.clone()]);
        let at = line_range.start + indent.byte_len;
        let opens = indent.columns < 4 && text.text[at..line_range.end].starts_with("{{{");
        (opens && !literal.iter().any(|block| block.contains(&at)))
            .then_some(FenceOpener { line_range, indent_len: indent.byte_len })
    })
}

/// Returns the range of each line of `text` that starts at or after the byte `from`, without its line feed.
fn line_spans(text: &str, from: usize) -> impl Iterator<Item = Range<usize>> + '_ {
    let mut start = from;
    std::iter::from_fn(move || {
        if start >= text.len() {
            return None;
        }
        let end = text[start..].find('\n').map_or(text.len(), |at| start + at);
        let line = start..end;
        start = end + 1;
        Some(line)
    })
}

/// Returns the indent of `line` in columns, with a tab to the next multiple of four, and the bytes of that indent.
fn indent_of(line: &str) -> LineIndent {
    let mut columns = 0;
    let mut byte_len = 0;
    for byte in line.bytes() {
        match byte {
            b' ' => columns += 1,
            b'\t' => columns += 4 - columns % 4,
            _ => break,
        }
        byte_len += 1;
    }
    LineIndent { columns, byte_len }
}

/// Copies the paragraph `region` of `text` to `target`, with a placeholder for each link `[[...]]`.
fn links(text: &Source, region: Range<usize>, target: &mut Source, fills: &mut BTreeMap<Place, Fill>) {
    let mut copied = region.start;
    for link in link_ranges(text, region.clone()) {
        copy_source(text, copied..link.start, target);
        let whole = slice(text, link.clone());
        // The cleaner inserts `[[` with no place for `{@linkplain}`, so key the fill by the first byte with one.
        let place = whole.places.iter().flatten().next().copied();
        push_placeholder(target, place);
        if let Some(place) = place {
            let split = split_wiki_link(text, link.start + 2..link.end - 2);
            let link_fill = Fill::Link {
                whole: runs_with_variables(Kind::Masked, &whole, fills),
                target: runs_with_variables(Kind::Masked, &split.target, fills),
                text: split.text.map(|text| {
                    let mut text_runs = runs_with_variables(Kind::Prose, &text, fills);
                    // The parser of `flexmark` reads no markup in the text of a wiki link.
                    mark_literal(&mut text_runs);
                    text_runs
                }),
            };
            fills.insert(place, link_fill);
        }
        copied = link.end;
    }
    copy_source(text, copied..region.end, target);
}

/// This is an opening bracket of the inline parser of flexmark: `[`, or the `[` of `![`.
struct Bracket {
    at: usize,
    image: bool,
    allowed: bool,
}

/// Returns the range of each link `[[...]]` of the paragraph `region` of `text`.
///
/// The ranges follow `parseCloseBracket` of `InlineParserImpl` in flexmark 0.64.8, with the processor of
/// `DocFlexmarkParser`, which requires a nesting of one bracket.
/// A `]` closes the last open bracket, and a bracket that a link disallows is text.
/// The `]` closes a link `[[...]]` when another bracket opens right before that bracket and a `]` follows.
/// Otherwise an inline link `[text](destination)` or a reference closes the bracket.
/// An inline link disallows each open non-image bracket before it.
/// An inline image, a reference and `[[...]]` do not.
/// A reference consumes a following `[label]` unless another `[...]` label follows it, so its `[` opens no bracket.
/// An escaped bracket and the text of a code span, an autolink and a tag of raw HTML are not brackets.
/// A link `[[...]]` that contains another one replaces it.
fn link_ranges(text: &Source, region: Range<usize>) -> Vec<Range<usize>> {
    let bytes = text.text.as_bytes();
    let end = region.end;
    let mut stack: Vec<Bracket> = Vec::new();
    let mut ranges: Vec<Range<usize>> = Vec::new();
    let mut at = region.start;
    while at < end {
        if let Some(next) = skip_inline(text, at, end) {
            at = next;
            continue;
        }
        match bytes[at] {
            b'!' if bytes.get(at + 1) == Some(&b'[') && at + 1 < end => {
                stack.push(Bracket { at: at + 1, image: true, allowed: true });
                at += 2;
            }
            b'[' => {
                stack.push(Bracket { at, image: false, allowed: true });
                at += 1;
            }
            b']' => at = close_bracket(text, at, end, &mut stack, &mut ranges),
            _ => at += text.text[at..].chars().next().map_or(1, char::len_utf8),
        }
    }
    ranges
}

/// Reads the `]` at `at` of `text` with the open brackets `stack`, and adds a link `[[...]]` to `ranges`.
/// It returns the index after what it reads.
fn close_bracket(
    text: &Source,
    at: usize,
    end: usize,
    stack: &mut Vec<Bracket>,
    ranges: &mut Vec<Range<usize>>,
) -> usize {
    let bytes = text.text.as_bytes();
    let after = at + 1;
    let Some(opener) = stack.last() else {
        return after;
    };
    if !opener.allowed {
        stack.pop();
        return after;
    }
    if let Some(close) = inline_link_end(text, after, end) {
        let is_image = opener.image;
        stack.pop();
        if !is_image {
            for bracket in stack.iter_mut().filter(|bracket| !bracket.image) {
                bracket.allowed = false;
            }
        }
        return close;
    }
    let is_nested = stack.len() >= 2 && stack[stack.len() - 2].at + 1 == opener.at;
    if is_nested && bytes.get(after) == Some(&b']') && after < end {
        let start = opener.at - 1;
        stack.pop();
        stack.pop();
        ranges.retain(|link| link.start < start);
        ranges.push(start..after + 1);
        return after + 1;
    }
    stack.pop();
    // `parseCloseBracket` in flexmark reverts an undefined reference label when another `[...]` label follows it.
    // A reference consumes the label after it, unless another label follows that one.
    if let Some(label) = label_end(text, after, end)
        && label_end(text, label, end).is_none()
    {
        return label;
    }
    after
}

/// Returns the end of the link label `[...]` at `at` of `text`, before `end`.
/// The label is a label of CommonMark, which contains no unescaped bracket.
fn label_end(text: &Source, at: usize, end: usize) -> Option<usize> {
    let bytes = &text.text.as_bytes()[..end];
    if bytes.get(at) != Some(&b'[') {
        return None;
    }
    let mut index = at + 1;
    while index < bytes.len() {
        match bytes[index] {
            b'\\' if bytes.get(index + 1).is_some_and(u8::is_ascii_punctuation) => index += 2,
            b'[' => return None,
            // CommonMark limits a link label to 999 characters between `[` and `]`.
            b']' => return (index - at <= 1000).then_some(index + 1),
            _ => index += 1,
        }
    }
    None
}

/// Returns the end of the destination and the title of an inline link at `at` of `text`, after its `)`, before `end`.
/// The destination is in angle brackets, or a run without blanks whose parentheses balance.
/// The title is in double quotation marks, single quotation marks or parentheses, after a blank.
fn inline_link_end(text: &Source, at: usize, end: usize) -> Option<usize> {
    let bytes = &text.text.as_bytes()[..end];
    if bytes.get(at) != Some(&b'(') {
        return None;
    }
    let blanks = |mut index: usize| {
        while bytes.get(index).is_some_and(|byte| matches!(byte, b' ' | b'\t' | b'\n')) {
            index += 1;
        }
        index
    };
    let mut index = blanks(at + 1);
    if bytes.get(index) == Some(&b'<') {
        index += 1;
        loop {
            match bytes.get(index)? {
                b'>' => break,
                b'<' | b'\n' => return None,
                b'\\' if bytes.get(index + 1).is_some_and(u8::is_ascii_punctuation) => index += 2,
                _ => index += 1,
            }
        }
        index += 1;
    } else {
        let mut depth = 0_usize;
        while let Some(&byte) = bytes.get(index) {
            match byte {
                b'\\' if bytes.get(index + 1).is_some_and(u8::is_ascii_punctuation) => index += 2,
                b'(' => {
                    depth += 1;
                    index += 1;
                }
                b')' if depth == 0 => break,
                b')' => {
                    depth -= 1;
                    index += 1;
                }
                byte if byte <= b' ' => break,
                _ => index += 1,
            }
        }
        if depth > 0 {
            return None;
        }
    }
    // `parseLinkTitle` reads a title only after a blank.
    let mut index = blanks(index);
    let has_preceding_blank = index > 0 && matches!(bytes[index - 1], b' ' | b'\t' | b'\n');
    if has_preceding_blank && let Some(&open) = bytes.get(index).filter(|byte| matches!(byte, b'"' | b'\'' | b'(')) {
        let close = if open == b'(' { b')' } else { open };
        let mut title = index + 1;
        while let Some(&byte) = bytes.get(title) {
            if byte == close {
                index = blanks(title + 1);
                break;
            }
            title += if byte == b'\\' && bytes.get(title + 1).is_some_and(u8::is_ascii_punctuation) { 2 } else { 1 };
        }
    }
    (bytes.get(index) == Some(&b')')).then_some(index + 1)
}

/// Returns the end of the escape, the code span or the HTML at `at` of `text`, before `end`.
/// A backslash escapes only ASCII punctuation, and a run of backticks with no closing run is text.
fn skip_inline(text: &Source, at: usize, end: usize) -> Option<usize> {
    let bytes = &text.text.as_bytes()[..end];
    match bytes[at] {
        b'\\' if bytes.get(at + 1).is_some_and(u8::is_ascii_punctuation) => Some(at + 2),
        b'`' => {
            let run = bytes[at..].iter().take_while(|&&byte| byte == b'`').count();
            let mut from = at + run;
            while from < bytes.len() {
                let Some(offset) = bytes[from..].iter().position(|&byte| byte == b'`') else {
                    break;
                };
                let start = from + offset;
                let len = bytes[start..].iter().take_while(|&&byte| byte == b'`').count();
                if len == run {
                    return Some(start + len);
                }
                from = start + len;
            }
            Some(at + run)
        }
        b'<' => HTML_OR_AUTOLINK.find(&text.text[at..end]).map(|tag_match| at + tag_match.end()),
        _ => None,
    }
}

/// Returns the target and the text of the link whose content is `content` of `text`.
///
/// `splitWikiLink` of Scaladoc 3.10.1 ends the target at the first space that no `\` escapes.
/// <!-- tersely-off[germanic-verb]: This line cites a section title of the guide verbatim. -->
/// The guide writes `[[meth(Int, Float)]]` as one target ("Why keep the Wiki syntax for links").
/// <!-- tersely-on -->
/// The code of Scaladoc 3.10.1 does not do so, and the reader follows the guide.
/// So a space inside a group of `QueryParser` does not end the target.
/// A group is an identifier in backticks, or a pair of parentheses or brackets of a signature.
/// A `(` without its `)` forms no group, so `[[pin(c:* pin]]` ends its target at the space, as Scaladoc 3.10.1 does.
/// A link with no text or with an empty text shows its target.
fn split_wiki_link(text: &Source, content: Range<usize>) -> SplitWikiLink {
    let bytes = text.text.as_bytes();
    let groups = groups(bytes, content.clone());
    let mut at = content.start;
    while at < content.end {
        if let Some(group) = groups.iter().find(|group| group.start == at) {
            at = group.end;
            continue;
        }
        match bytes[at] {
            b'\\' => at += 1,
            b' ' => {
                let rest = (at + 1 < content.end).then(|| slice(text, at + 1..content.end));
                return SplitWikiLink { target: slice(text, content.start..at), text: rest };
            }
            _ => {}
        }
        at += 1;
    }
    SplitWikiLink { target: slice(text, content), text: None }
}

/// Returns the range of each outermost group of `range` of `bytes`, as `split_wiki_link` defines a group.
/// A closing bracket that does not match the last open one closes no group.
fn groups(bytes: &[u8], range: Range<usize>) -> Vec<Range<usize>> {
    let mut group_ranges: Vec<Range<usize>> = Vec::new();
    let mut open: Vec<(usize, u8)> = Vec::new();
    let mut at = range.start;
    while at < range.end {
        match bytes[at] {
            b'\\' => at += 1,
            b'`' => {
                if let Some(close) = bytes[at + 1..range.end].iter().position(|&byte| byte == b'`') {
                    if open.is_empty() {
                        group_ranges.push(at..at + close + 2);
                    }
                    at += close + 1;
                }
            }
            b'(' => open.push((at, b')')),
            b'[' => open.push((at, b']')),
            byte @ (b')' | b']') if open.last().is_some_and(|&(_, close)| close == byte) => {
                if let Some((start, _)) = open.pop()
                    && open.is_empty()
                {
                    group_ranges.push(start..at + 1);
                }
            }
            _ => {}
        }
        at += 1;
    }
    group_ranges
}

fn slice(text: &Source, range: Range<usize>) -> Source {
    let mut result = Source::default();
    copy_source(text, range, &mut result);
    result
}

/// Returns `runs` with each placeholder replaced by the bytes that it represents.
///
/// A variable is code.
/// In a code span, a link is code too.
/// Elsewhere, a link with a text produces its text as prose.
/// Elsewhere, a link without a text produces its target as code.
pub(super) fn restore(runs: Vec<Run>, fills: &BTreeMap<Place, Fill>) -> Vec<Run> {
    fill_placeholders(runs, |place, outer_kind| {
        Some(match fills.get(&place)? {
            Fill::Variable(bytes) => vec![Run::new(Kind::Masked, bytes.text.clone(), bytes.places.clone())],
            Fill::Link { whole, .. } if outer_kind == Kind::Masked => whole.clone(),
            Fill::Link { target, text, .. } => text.as_ref().unwrap_or(target).clone(),
        })
    })
}

/// Returns the part `link_part` of a link as runs of the kind `kind`, with the bytes of each variable as code.
/// A line feed of `link_part` is a break, as in the text around the link.
fn runs_with_variables(kind: Kind, link_part: &Source, fills: &BTreeMap<Place, Fill>) -> Vec<Run> {
    restore(link_part.runs_of_kind(kind), fills)
}
