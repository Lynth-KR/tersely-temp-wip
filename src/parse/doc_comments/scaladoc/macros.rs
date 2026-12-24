// SPDX-License-Identifier: MIT AND Apache-2.0
//! This module ports the step of the Scala 3.10.1 compiler that cooks a doc comment before Scaladoc reads it.
//!
//! `cookedDocComment` in `Comments.scala` removes each section of `@define` and replaces each `@inheritdoc`.
//! `expandVariables` then replaces each variable with its definition.
//! The reader expands no variable, because a definition can originate in another comment or a parent class.
//! So a variable becomes a placeholder whose bytes return as code, and each definition becomes a text of its own.
//!
//! This file ports code of the Scala 3 compiler (Apache License 2.0), and Tersely changed it.

use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::LazyLock;

use regex::Regex;

use super::copy_source;
use crate::parse::ir::map::Place;
use crate::parse::markdown::Source;
use crate::parse::markdown::placeholder::push_placeholder;

/// This is the comment after the step of the compiler, with the definitions that the step removes from it.
pub(super) struct CookedComment {
    /// This is the comment without its sections of `@define`, without `@inheritdoc`, and with a placeholder for each
    /// variable.
    pub(super) text: Source,
    /// This contains the definition of each section of `@define`, with a placeholder for each variable.
    pub(super) definitions: Vec<Source>,
    /// This contains the bytes of each variable, by the place of its `$`.
    pub(super) variables: BTreeMap<Place, Source>,
}

/// This matches the inline form of `@inheritdoc`, which `replaceInheritDocToInheritdoc` converts to `@inheritdoc`.
static INHERIT_DOC: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"\{@inheritDoc\p{Zs}*\}"));

/// Returns the comment `raw`, from `/**` to `*/`, after the step of the compiler.
///
/// The compiler removes each section of `@define` and all text after it (`removeSections`).
/// The guide does not mention that removal, so the reader removes only the sections, and a tag after them stays.
/// The guide says that `@inheritdoc` inherits the comment of the parent, so the reader drops `@inheritdoc`.
pub(super) fn cook(raw: &Source) -> CookedComment {
    let sections = tag_index(raw.text.as_bytes());
    let defines: Vec<Range<usize>> =
        sections.into_iter().filter(|section| starts_with_tag(&raw.text, section.start, "@define")).collect();
    let mut text = Source::default();
    let mut definitions = Vec::new();
    let mut at = 0;
    for section in &defines {
        copy_source(raw, at..section.start, &mut text);
        definitions.push(definition(raw, section.clone()));
        at = section.end;
    }
    copy_source(raw, at..raw.text.len(), &mut text);
    let text = remove_inherit_doc(&text);
    let mut variables = BTreeMap::new();
    let text = mark_variables(&text, &mut variables);
    let definitions = definitions.iter().map(|definition| mark_variables(definition, &mut variables)).collect();
    CookedComment { text, definitions, variables }
}

/// Returns `source` without `{@inheritDoc}` and `@inheritdoc`, as `cookedDocComment` replaces each of them.
/// It replaces every `@inheritdoc`, also one inside a word, such as the one in `@inheritdocs`.
fn remove_inherit_doc(source: &Source) -> Source {
    let mut without_inline = Source::default();
    let mut at = 0;
    for tag_match in INHERIT_DOC.find_iter(&source.text) {
        copy_source(source, at..tag_match.start(), &mut without_inline);
        at = tag_match.end();
    }
    copy_source(source, at..source.text.len(), &mut without_inline);
    let mut result = Source::default();
    let mut at = 0;
    for (start, _) in without_inline.text.match_indices("@inheritdoc") {
        copy_source(&without_inline, at..start, &mut result);
        at = start + "@inheritdoc".len();
    }
    copy_source(&without_inline, at..without_inline.text.len(), &mut result);
    result
}

/// Returns the definition of the section of `@define` at `section` of `raw`, as `getDefs` extracts it.
/// The name of the variable follows `@define` and its blanks, and the rest of the section is the definition.
/// The definition loses the blanks before it, other than line feeds and carriage returns, and the blanks after it.
/// It also loses the blanks and the stars at its end, which are the margin of the line of the next tag.
fn definition(raw: &Source, section: Range<usize>) -> Source {
    let bytes = raw.text.as_bytes();
    let name_start = skip_whitespace(bytes, section.start + "@define".len()).min(section.end);
    let name_end = skip_variable(&bytes[..section.end], name_start);
    let mut from = name_end;
    while from < section.end && is_trim_blank(bytes[from]) {
        from += 1;
    }
    let mut to = section.end;
    while to > from && is_java_space(bytes[to - 1]) {
        to -= 1;
    }
    let stars = bytes[from..to].iter().rev().take_while(|&&byte| byte == b'*').count();
    if stars > 0 {
        let before = &bytes[from..to - stars];
        let blanks = before.iter().rev().take_while(|&&byte| is_java_space(byte)).count();
        if blanks > 0 {
            to -= stars + blanks;
        }
    }
    let mut result = Source::default();
    copy_source(raw, from..to, &mut result);
    result
}

/// Reports whether `byte` is a blank of `[\s&&[^\n\r]]`, the blanks that `Trim` removes before a definition.
fn is_trim_blank(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | 0x0B | 0x0C)
}

/// Reports whether `byte` is a blank of `\s` in a regular expression of Java.
pub(super) fn is_java_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\n' | 0x0B | 0x0C | b'\r')
}

/// Returns `source` with a placeholder for each variable that `expandVariables` finds, and adds the bytes of each
/// variable to `variables`.
///
/// The scan skips the text between two backticks and between two fences of three backticks, and an unclosed one runs to
/// the end.
/// A `$` after a `\` is not a variable, and the compiler then drops that `\` (`str.replace("\\$", "$")`).
/// The compiler retains a variable without a definition as written.
/// The reader cannot distinguish a variable with a definition from a variable without one.
/// So every variable becomes code.
fn mark_variables(source: &Source, variables: &mut BTreeMap<Place, Source>) -> Source {
    let bytes = source.text.as_bytes();
    let mut variable_ranges = Vec::new();
    let mut at = 0;
    while let Some(offset) = bytes[at..].iter().position(|&byte| byte == b'$' || byte == b'`') {
        let idx = at + offset;
        if bytes[idx] == b'`' {
            let next = if bytes[idx + 1..].starts_with(b"``") {
                find_bytes(bytes, b"```", idx + 1).map_or(bytes.len(), |end| end + 2)
            } else {
                find_bytes(bytes, b"`", idx + 1).unwrap_or(bytes.len())
            };
            at = next + 1;
        } else if idx == 0 || bytes[idx - 1] != b'\\' {
            let end = skip_variable(bytes, idx + 1);
            if !variable_name(&source.text[idx + 1..end]).is_empty() {
                variable_ranges.push(idx..end);
            }
            at = end + 1;
        } else {
            at = idx + 1;
        }
        if at > bytes.len() {
            break;
        }
    }
    let mut out = Source::default();
    let mut at = 0;
    for range in variable_ranges {
        copy_unescaped(source, at..range.start, &mut out);
        let place = source.places[range.start];
        push_placeholder(&mut out, place);
        if let Some(place) = place {
            let mut bytes = Source::default();
            copy_source(source, range.clone(), &mut bytes);
            variables.insert(place, bytes);
        }
        at = range.end;
    }
    copy_unescaped(source, at..source.text.len(), &mut out);
    out
}

/// Copies the bytes of `range` of `source` to `target`, without the `\` of each `\$`.
fn copy_unescaped(source: &Source, range: Range<usize>, target: &mut Source) {
    let mut at = range.start;
    for (offset, _) in source.text[range.clone()].match_indices("\\$") {
        copy_source(source, at..range.start + offset, target);
        at = range.start + offset + 1;
    }
    copy_source(source, at..range.end, target);
}

/// Returns the index of the first `needle` in `bytes` at or after `from`.
fn find_bytes(bytes: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    bytes.get(from..)?.windows(needle.len()).position(|window| window == needle).map(|at| from + at)
}

/// Returns the name of a variable, without a pair of braces around it and without the blanks inside them
/// (`variableName`).
fn variable_name(text: &str) -> &str {
    match text.strip_prefix('{').and_then(|text| text.strip_suffix('}')) {
        Some(inner) => inner.trim_matches(|ch: char| ch <= ' '),
        None => text,
    }
}

/// Returns the index after the variable at `start` of `bytes`, or `start` when no variable is there (`skipVariable`).
/// A variable is a name in braces, or a run of ASCII letters and digits (`isVarPart` of `Chars.scala`).
fn skip_variable(bytes: &[u8], start: usize) -> usize {
    if bytes.get(start) == Some(&b'{') {
        return bytes[start + 1..].iter().position(|&byte| byte == b'}').map_or(start, |at| start + 1 + at + 1);
    }
    start + bytes[start.min(bytes.len())..].iter().take_while(|byte| byte.is_ascii_alphanumeric()).count()
}

/// Returns the index of `bytes` after `start` and the spaces, tabs and carriage returns there (`skipWhitespace`).
fn skip_whitespace(bytes: &[u8], start: usize) -> usize {
    start + bytes.get(start..).map_or(0, |rest| rest.iter().take_while(|&&byte| is_whitespace(byte)).count())
}

/// Reports whether `byte` is whitespace for `isWhitespace` of `Chars.scala`.
/// That whitespace is a space, a tab, or a carriage return.
fn is_whitespace(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\r')
}

/// Returns the index of `bytes` after the line feed at `start`, its blanks, and one `*` or `/**` with its blanks
/// (`skipLineLead`).
fn skip_line_lead(bytes: &[u8], start: usize) -> usize {
    if start == bytes.len() {
        return start;
    }
    let idx = skip_whitespace(bytes, start + 1);
    if bytes.get(idx) == Some(&b'*') {
        skip_whitespace(bytes, idx + 1)
    } else if bytes[idx.min(bytes.len())..].starts_with(b"/**") {
        skip_whitespace(bytes, idx + 3)
    } else {
        idx
    }
}

/// Returns the index of the next line feed at or after `start`, or the index after a `/**` before it (`skipToEol`).
fn skip_to_eol(bytes: &[u8], start: usize) -> usize {
    let mut at = start;
    loop {
        if bytes[at.min(bytes.len())..].starts_with(b"/**") && at + 2 < bytes.len() {
            return at + 3;
        }
        if at < bytes.len() && bytes[at] != b'\n' {
            at += 1;
        } else {
            return at;
        }
    }
}

/// Returns the start of each tagged section of `bytes`, the index of an `@` after the lead of a line (`findAll`).
fn find_all(bytes: &[u8]) -> Vec<usize> {
    let mut starts = Vec::new();
    let mut start = 0;
    loop {
        let mut idx = skip_line_lead(bytes, skip_to_eol(bytes, start));
        while idx < bytes.len() && bytes[idx] != b'@' {
            idx = skip_line_lead(bytes, skip_to_eol(bytes, idx));
        }
        if idx >= bytes.len() {
            return starts;
        }
        starts.push(idx);
        start = idx;
    }
}

/// Returns the range of each tagged section of the comment `bytes` (`tagIndex`).
/// A section runs to the start of the next one, and the last one to the two bytes of `*/`.
/// After the first `@usecase`, only another `@usecase` starts a section, and `@inheritdoc` never starts one.
pub(super) fn tag_index(bytes: &[u8]) -> Vec<Range<usize>> {
    let mut indices = find_all(bytes);
    if let Some(first) = indices.iter().position(|&at| bytes[at..].starts_with(b"@usecase")) {
        let usecases: Vec<usize> =
            indices[first..].iter().copied().filter(|&at| bytes[at..].starts_with(b"@usecase")).collect();
        indices.truncate(first);
        indices.extend(usecases);
    }
    indices.retain(|&at| !bytes[at..].starts_with(b"@inheritdoc"));
    let end = bytes.len().saturating_sub(2);
    let mut ranges = Vec::new();
    for (index, &start) in indices.iter().enumerate() {
        let stop = indices.get(index + 1).copied().unwrap_or(end);
        ranges.push(start..stop.max(start));
    }
    ranges
}

/// Reports whether the text at `start` of `text` is the tag `tag`, with no character of an identifier after it
/// (`startsWithTag`).
fn starts_with_tag(text: &str, start: usize, tag: &str) -> bool {
    text[start..].starts_with(tag) && !text[start + tag.len()..].chars().next().is_some_and(is_identifier_part)
}

/// Reports whether `ch` continues an identifier of Scala: `$`, or a character that `Character.isUnicodeIdentifierPart`
/// of Java 25 accepts (`isIdentifierPart` of `Chars.scala`).
fn is_identifier_part(ch: char) -> bool {
    static PART: LazyLock<Regex> = LazyLock::new(|| {
        // The trailing code points add UAX #31 `Other_ID_Continue` and `Other_ID_Start`.
        // `\p{Cf}` already covers ZWJ and ZWNJ.
        crate::compile_regex(
            r"^[\p{L}\p{Nl}\p{Pc}\p{Nd}\p{Mn}\p{Mc}\p{Cf}\x{0}-\x{8}\x{E}-\x{1B}\x{7F}-\x{9F}\x{B7}\x{387}\x{1369}-\x{1371}\x{19DA}\x{30FB}\x{FF65}\x{1885}\x{1886}\x{2118}\x{212E}\x{309B}\x{309C}]$",
        )
    });
    ch == '$' || PART.is_match(ch.encode_utf8(&mut [0; 4]))
}
