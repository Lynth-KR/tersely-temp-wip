// SPDX-License-Identifier: MIT AND Apache-2.0
//! This module finds the extent of the names that open a tag: the name of a named tag and the target of a link.
//!
//! The manual names these parts but not their ends.
//! So the name follows `extractTagName` in `src/lib/converter/comments/tagName.ts` of TypeDoc 0.28.20.
//! The target ends where the manual of TypeDoc ends it: at the pipe, or else at the first whitespace.
//! Both read characters, so a position here is an index into a slice of characters.
//!
//! This file ports code of TypeDoc (Apache License 2.0), and Tersely changed it.

use super::text::is_space;

/// Returns the end of the head of a named tag in `text`, which is the first text of its content.
/// The head is the whitespace before the name, the name, and all whitespace and dashes after it.
/// The name runs up to whitespace outside brackets, so `[x = "a b"]` is one name with its default.
/// In brackets, a quotation mark opens a string up to the same quotation mark.
/// A backslash in that string escapes the next character.
/// Outside brackets, a quotation mark still shields brackets and backslashes until the matching mark or whitespace.
pub(super) fn head_end(text: &[char]) -> usize {
    let mut pos = skip(text, 0, is_space);
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    while pos < text.len() && (depth > 0 || !is_space(text[pos])) {
        if let Some(open) = quote {
            if text[pos] == open {
                quote = None;
                pos += 1;
            } else if text[pos] == '\\' {
                pos += 2;
            } else {
                pos += 1;
            }
        } else {
            match text[pos] {
                '"' | '\'' | '`' => quote = Some(text[pos]),
                '[' => depth += 1,
                ']' => depth -= 1,
                _ => {}
            }
            pos += 1;
        }
    }
    skip(text, pos.min(text.len()), |ch| is_space(ch) || ch == '-')
}

fn skip(text: &[char], mut pos: usize, take: impl Fn(char) -> bool) -> usize {
    while pos < text.len() && take(text[pos]) {
        pos += 1;
    }
    pos
}

/// Returns the end of the target of a link whose text `text` has no whitespace at its start.
/// [Link](https://typedoc.org/documents/Tags.__link_.html) separates the target from the label by a pipe or by
/// whitespace.
/// So the target runs up to the first pipe, without the whitespace before it, and with no pipe it runs up to the first
/// whitespace.
/// A double quotation mark opens a quoted name of a declaration reference.
/// The next double quotation mark closes it, and a backslash escapes the character after it there.
/// A pipe or whitespace inside a quoted name ends nothing, and a quotation mark that nothing closes runs to the end.
pub(super) fn target_end(text: &[char]) -> usize {
    let mut space = None;
    let mut pipe = None;
    let mut is_quoted = false;
    let mut at = 0;
    while at < text.len() {
        let ch = text[at];
        if is_quoted {
            match ch {
                '\\' => at += 1,
                '"' => is_quoted = false,
                _ => {}
            }
        } else if ch == '"' {
            is_quoted = true;
        } else if ch == '|' {
            pipe = Some(at);
            break;
        } else if space.is_none() && is_space(ch) {
            space = Some(at);
        }
        at += 1;
    }
    match pipe {
        Some(pipe) => text[..pipe].iter().rposition(|&ch| !is_space(ch)).map_or(0, |last| last + 1),
        None => space.unwrap_or(text.len()),
    }
}
