// SPDX-License-Identifier: MIT AND Apache-2.0
//! This module ports `Preparser.scala` of Scaladoc 3.10.1, which splits the lines of a comment into its main
//! description and its tags.
//!
//! This file ports code of Scaladoc (Apache License 2.0), and Tersely changed it.

use std::collections::VecDeque;
use std::ops::Range;
use std::sync::LazyLock;

use regex::{Captures, Regex};

use super::copy_source;
use crate::parse::markdown::Source;

/// This is one tag of a comment, in the order of the source.
pub(super) struct Tag {
    /// This is the name of the tag, without its `@`.
    pub(super) name: String,
    /// This is the symbol of a tag that accepts one (`SymbolTagRegex`), which the tests compare with Scaladoc.
    #[cfg(test)]
    pub(super) symbol: Option<String>,
    pub(super) text: Source,
}

pub(super) struct PreparsedComment {
    pub(super) body: Source,
    pub(super) tags: Vec<Tag>,
}

/// This struct contains the slices of a line split around a code-block delimiter marker.
struct SplitLine {
    before: Source,
    marker: Source,
    after: Source,
}

/// These are the character classes of Java that the patterns of `CommentRegex.scala` use.
/// `.` matches no line terminator of Java, and `\s` matches the six blanks of ASCII.
const DOT: &str = r"[^\n\r\x{85}\x{2028}\x{2029}]";
const SPACE: &str = r"[ \t\n\x0B\x0C\r]";
const NOT_SPACE: &str = r"[^ \t\n\x0B\x0C\r]";

/// This matches a line with the start of a code block (`CodeBlockStartRegex`).
static CODE_START: LazyLock<Regex> =
    LazyLock::new(|| crate::compile_regex(&format!(r"^({DOT}*?)(\{{\{{\{{|```)({DOT}*)$")));

/// This matches a line with the end of a code block (`CodeBlockEndRegex`).
static CODE_END: LazyLock<Regex> =
    LazyLock::new(|| crate::compile_regex(&format!(r"^({DOT}*?)(\}}\}}\}}|```)({DOT}*)$")));

/// This matches the first line of an HTML block of `pre` (start condition 1 of an HTML block of CommonMark).
/// Unlike this pattern, Scaladoc 3.10.1 reads a `<pre>` anywhere on a line, also in a code span.
static PRE_START: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"^ {0,3}<(?i:pre)(?:[ \t>]|$)"));

/// This matches the last line of an HTML block of `pre`.
static PRE_END: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"</(?i:pre)>"));

/// This matches a line with a tag that accepts a symbol (`SymbolTagRegex`).
static SYMBOL_TAG: LazyLock<Regex> = LazyLock::new(|| {
    crate::compile_regex(&format!(
        r"^{SPACE}*@(param|tparam|throws|groupdesc|groupname|groupprio){SPACE}+({NOT_SPACE}*){SPACE}*({DOT}*)$"
    ))
});

/// This matches a line with a tag and a text after it (`SimpleTagRegex`).
static SIMPLE_TAG: LazyLock<Regex> =
    LazyLock::new(|| crate::compile_regex(&format!(r"^{SPACE}*@({NOT_SPACE}+){SPACE}+({DOT}*)$")));

/// This matches a line with only a tag (`SingleTagRegex`).
static SINGLE_TAG: LazyLock<Regex> =
    LazyLock::new(|| crate::compile_regex(&format!(r"^{SPACE}*@({NOT_SPACE}+){SPACE}*$")));

/// Returns the main description and the tags of the comment of `lines`, as `Preparser.preparse` reads them.
///
/// A tag starts at a line that the patterns of tags match outside a code block and outside an HTML block of `pre`.
/// The lines after that line join the content of the tag.
/// `Preparser.scala` removes an empty line inside the content of a tag, so two paragraphs become one.
/// The guide of Scaladoc says that the text is CommonMark, so this function retains the empty line.
/// A marker of a code block in the middle of a line splits the line around it.
/// The pre-parser removes the blanks before a code-block marker at the start of a line.
/// After a tag, a marker of a code block joins the content of the tag without the rest of its line.
/// The rules for code-block markers do not apply to the lines of an HTML block of `pre`.
/// The pre-parser retains the content of each tag, also one that Scaladoc 3.10.1 drops later.
pub(super) fn preparse(lines: Vec<Source>) -> PreparsedComment {
    let mut queue: VecDeque<Source> = lines.into();
    let mut body = Source::default();
    let mut tags: Vec<Tag> = Vec::new();
    let mut in_code_block = false;
    let mut is_in_pre = false;
    while let Some(line) = queue.pop_front() {
        // A line of an HTML block of `pre`, such as `@tailrec` in an example, is not a tag.
        if is_in_pre || !in_code_block && PRE_START.is_match(&line.text) {
            is_in_pre = !PRE_END.is_match(&line.text);
            match tags.last_mut() {
                Some(tag) => add_line(&mut tag.text, &line),
                None => add_line(&mut body, &line),
            }
            continue;
        }
        if !in_code_block && let Some(captures) = CODE_START.captures(&line.text) {
            let split = split_at_marker(&line, &captures);
            let is_before_blank = is_blank(&split.before);
            let is_after_blank = is_blank(&split.after);
            let is_fence = split.marker.text == "```";
            if !is_before_blank && !is_after_blank && is_fence {
                queue.push_front(join_sources(&split.marker, &split.after));
                queue.push_front(split.before);
            } else if !is_before_blank && !is_after_blank {
                queue.push_front(split.after);
                queue.push_front(split.marker);
                queue.push_front(split.before);
            } else if !is_before_blank {
                queue.push_front(split.marker);
                queue.push_front(split.before);
            } else if !is_after_blank && !is_fence {
                queue.push_front(split.after);
                queue.push_front(split.marker);
                in_code_block = true;
            } else {
                match tags.last_mut() {
                    Some(tag) => add_line(&mut tag.text, &split.marker),
                    None => add_line(&mut body, &join_sources(&split.marker, &split.after)),
                }
                in_code_block = true;
            }
            continue;
        }
        // `Preparser.scala` matches `CodeBlockEndRegex` even outside a code block.
        // It splits the line and parses any prefix with `inCodeBlock` enabled.
        if let Some(captures) = CODE_END.captures(&line.text) {
            let split = split_at_marker(&line, &captures);
            let is_before_blank = is_blank(&split.before);
            let is_after_blank = is_blank(&split.after);
            if !is_before_blank && !is_after_blank {
                queue.push_front(split.after);
                queue.push_front(split.marker);
                queue.push_front(split.before);
                in_code_block = true;
            } else if !is_before_blank {
                queue.push_front(split.marker);
                queue.push_front(split.before);
                in_code_block = true;
            } else if !is_after_blank {
                queue.push_front(split.after);
                queue.push_front(split.marker);
                in_code_block = false;
            } else {
                match tags.last_mut() {
                    Some(tag) => add_line(&mut tag.text, &split.marker),
                    None => add_line(&mut body, &split.marker),
                }
                in_code_block = false;
            }
            continue;
        }
        if !in_code_block && let Some(tag) = tag_of(&line) {
            is_in_pre = opens_pre(&tag.text);
            tags.push(tag);
            continue;
        }
        if let Some(tag) = tags.last_mut() {
            add_line(&mut tag.text, &line);
        } else {
            if !body.text.is_empty() {
                body.text.push('\n');
                body.places.push(None);
            }
            copy_source(&line, 0..line.text.len(), &mut body);
        }
    }
    PreparsedComment { body, tags }
}

/// Reports whether `text` starts an HTML block of `pre` that a later line ends.
fn opens_pre(text: &Source) -> bool {
    PRE_START.is_match(&text.text) && !PRE_END.is_match(&text.text)
}

/// Returns the tag that starts `line`, by the patterns of a tag with a symbol, with a text and alone, in that order.
fn tag_of(line: &Source) -> Option<Tag> {
    let slice = |range: Range<usize>| {
        let mut result = Source::default();
        copy_source(line, range, &mut result);
        result
    };
    if let Some(captures) = SYMBOL_TAG.captures(&line.text) {
        let (name, text) = (captures.get(1)?, captures.get(3)?);
        return Some(Tag {
            name: name.as_str().to_string(),
            #[cfg(test)]
            symbol: captures.get(2).map(|symbol| symbol.as_str().to_string()),
            text: slice(text.range()),
        });
    }
    if let Some(captures) = SIMPLE_TAG.captures(&line.text) {
        let (name, text) = (captures.get(1)?, captures.get(2)?);
        return Some(Tag {
            name: name.as_str().to_string(),
            #[cfg(test)]
            symbol: None,
            text: slice(text.range()),
        });
    }
    let captures = SINGLE_TAG.captures(&line.text)?;
    Some(Tag {
        name: captures.get(1)?.as_str().to_string(),
        #[cfg(test)]
        symbol: None,
        text: Source::default(),
    })
}

/// Returns the text before a code-block marker, the marker and the text after it.
/// It copies these parts from the groups of `captures` in `line`.
fn split_at_marker(line: &Source, captures: &Captures<'_>) -> SplitLine {
    let part = |group: usize| {
        let mut result = Source::default();
        if let Some(range) = captures.get(group).map(|matched| matched.range()) {
            copy_source(line, range, &mut result);
        }
        result
    };
    SplitLine { before: part(1), marker: part(2), after: part(3) }
}

fn join_sources(first: &Source, second: &Source) -> Source {
    let mut result = Source::default();
    copy_source(first, 0..first.text.len(), &mut result);
    copy_source(second, 0..second.text.len(), &mut result);
    result
}

/// Adds a line feed and `line` to `text`.
fn add_line(text: &mut Source, line: &Source) {
    text.text.push('\n');
    text.places.push(None);
    copy_source(line, 0..line.text.len(), text);
}

/// Reports whether `text` is empty after `trim` of Java, which removes each character up to a space.
fn is_blank(text: &Source) -> bool {
    text.text.chars().all(|ch| ch <= ' ')
}
