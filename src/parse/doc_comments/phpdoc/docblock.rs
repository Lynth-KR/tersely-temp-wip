// SPDX-License-Identifier: MIT
//! This module ports the split of a `DocBlock` in `ReflectionDocBlock` 5.6.7, and the parts of its tags that read a
//! body with a pattern.
//!
//! The parsing functions work on a `Source`.
//! So each byte that stays retains its place, and each byte that the original removes is absent from the text.
//! A function here names the function of the original that it follows.
//!
//! This file ports code of `ReflectionDocBlock` 5.6.7, of `reflection-common` 2.2.0 and of `type-resolver` 1.12.0 (MIT
//! License), and Tersely changed it.

use std::ops::Range;
use std::sync::LazyLock;

use crate::parse::extract::{CommentLineOffset, Line};
use crate::parse::markdown::Source;

/// Reports whether `byte` is one that `trim` of PHP removes: a space, `\t`, `\n`, `\r`, NUL or `\v`.
fn is_trimmed(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\n' | b'\r' | 0 | 0x0b)
}

/// Reports whether `ch` is one that `trim` of PHP removes.
fn is_trimmed_char(ch: char) -> bool {
    u8::try_from(ch).is_ok_and(is_trimmed)
}

/// Returns the range of `text` without the bytes at its ends that `trim` of PHP removes.
pub(super) fn trimmed_range(text: &str) -> Range<usize> {
    let start = text.bytes().position(|byte| !is_trimmed(byte)).unwrap_or(text.len());
    let end = text.bytes().rposition(|byte| !is_trimmed(byte)).map_or(start, |at| at + 1);
    start..end.max(start)
}

/// Returns the bytes `range` of `source`, with their places.
pub(super) fn slice(source: &Source, range: Range<usize>) -> Source {
    Source { text: source.text[range.clone()].to_string(), places: source.places[range].to_vec() }
}

/// Adds the bytes `range` of `source` to `out`, with their places.
pub(super) fn copy(source: &Source, range: Range<usize>, out: &mut Source) {
    out.text.push_str(&source.text[range.clone()]);
    out.places.extend_from_slice(&source.places[range]);
}

/// Returns `source` without the bytes at its ends that `trim` of PHP removes.
pub(super) fn trim(source: &Source) -> Source {
    slice(source, trimmed_range(&source.text))
}

/// Ports `stripDocComment` of `DocBlockFactory.php`.
///
/// The pattern `[ \t]*(?:\/\*\*|\*\/|\*)?[ \t]?(.*)?` removes the blanks at the start of each line, then `/**`, `*/` or
/// `*`, then one space or tab.
/// The text loses the bytes at its ends that `trim` removes, and then a `*/` at its end and the blanks before it.
pub(super) fn strip(lines: &[Line]) -> Source {
    let mut out = Source::default();
    for (index, line) in lines.iter().enumerate() {
        if index > 0 {
            out.text.push('\n');
            out.places.push(None);
        }
        let text = line.text_with_syntax.as_str();
        let mut at = text.bytes().take_while(|&byte| matches!(byte, b' ' | b'\t')).count();
        for marker in ["/**", "*/", "*"] {
            if text[at..].starts_with(marker) {
                at += marker.len();
                break;
            }
        }
        if matches!(text.as_bytes().get(at), Some(b' ' | b'\t')) {
            at += 1;
        }
        let range = line.range_from(CommentLineOffset::new(at));
        out.places.extend(line.places_in(&range));
        out.text.push_str(line.text_in(&range));
    }
    let mut res = trim(&out);
    if res.text.ends_with("*/") {
        res = trim(&slice(&res, 0..res.text.len() - 2));
    }
    res
}

/// This struct contains the raw sections returned by `splitDocBlock`: the summary, the description and the tags.
pub(super) struct SplitDocBlock {
    pub(super) summary: Source,
    pub(super) description: Source,
    pub(super) tags: Source,
}

/// This is the pattern of `splitDocBlock` of `DocBlockFactory.php`, without the comments of its extended form.
/// Its groups are the template marker, the summary, the description and the tags.
static SPLIT: LazyLock<fancy_regex::Regex> = LazyLock::new(|| {
    crate::compile_fancy_regex(concat!(
        r"\A(?:(#@\+|#@-)\n?)?",
        r"(?:(?!@\pL)([^\n.]+(?:(?!\.\n|\n{2})[\n.]*(?![ \t]*@\pL)[^\n.]+)*\.?)?)",
        r"(?:\s*(?!@\pL)([^\n]+(?:\n+(?![ \t]*@\pL)[^\n]+)*))?",
        r"(\s+[\s\S]*)?",
    ))
});

/// These are the horizontal blanks of `\h` in PCRE.
fn is_horizontal(ch: char) -> bool {
    matches!(
        ch,
        '\t' | ' ' | '\u{a0}' | '\u{1680}' | '\u{180e}' | '\u{2000}'
            ..='\u{200a}' | '\u{202f}' | '\u{205f}' | '\u{3000}'
    )
}

/// Ports `splitDocBlock` of `DocBlockFactory.php`.
/// A text that starts with `@` is all tags.
/// Otherwise, this function removes the blanks at the end of each line, and the pattern splits the text.
/// The template marker is not part of the result.
pub(super) fn split(text: &Source) -> SplitDocBlock {
    if text.text.starts_with('@') {
        return SplitDocBlock { summary: Source::default(), description: Source::default(), tags: text.clone() };
    }
    let mut cleaned_source = Source::default();
    let mut start = 0;
    for (at, _) in text.text.match_indices('\n').chain(std::iter::once((text.text.len(), ""))) {
        let line = &text.text[start..at];
        let end = start + line.trim_end_matches(is_horizontal).len();
        copy(text, start..end, &mut cleaned_source);
        if at < text.text.len() {
            copy(text, at..at + 1, &mut cleaned_source);
        }
        start = at + 1;
    }
    match SPLIT.captures(&cleaned_source.text) {
        Ok(Some(captures)) => {
            let group = |index: usize| {
                captures.get(index).map_or_else(Source::default, |part| slice(&cleaned_source, part.range()))
            };
            SplitDocBlock { summary: group(2), description: group(3), tags: group(4) }
        }
        // The pattern of PCRE finds a match for every text, so only a limit of the engine reaches this branch.
        // Then the whole text is the description, so the text remains prose.
        Ok(None) | Err(_) => {
            SplitDocBlock { summary: Source::default(), description: cleaned_source, tags: Source::default() }
        }
    }
}

/// Ports `filterTagBlock` and `splitTagBlockIntoTagLines` of `DocBlockFactory.php`, and the `trim` of each tag line in
/// `parseTagBlock`.
/// A line that starts with `@` starts a tag, and every other line belongs to the tag before it.
/// If a block does not start with `@`, the original throws, so its first part is not a tag and remains whole.
pub(super) fn tag_lines(tags: &Source) -> Vec<Source> {
    let tags = trim(tags);
    let mut lines: Vec<Range<usize>> = Vec::new();
    let mut start = 0;
    for (at, _) in tags.text.match_indices('\n').chain(std::iter::once((tags.text.len(), ""))) {
        let line = &tags.text[start..at];
        match lines.last_mut() {
            Some(last) if !line.starts_with('@') => last.end = at,
            _ => lines.push(start..at),
        }
        start = at + 1;
    }
    lines.into_iter().map(|range| trim(&slice(&tags, range))).filter(|line| !line.text.is_empty()).collect()
}

/// Reports whether `ch` is a word character of `\w` in PCRE with the flag `u` of PHP: a letter, a digit or `_`.
fn is_word(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

/// Reports whether `ch` belongs to a tag name: `[\w\-\_\\:]` (`REGEX_TAGNAME` of `StandardTagFactory.php`).
pub(super) fn is_name_char(ch: char) -> bool {
    is_word(ch) || matches!(ch, '-' | '\\' | ':')
}

/// This struct pairs the byte range of a tag name with the trimmed tag body.
pub(super) struct SplitTag {
    pub(super) name_range: Range<usize>,
    pub(super) body: Source,
}

/// Ports `extractTagParts` of `StandardTagFactory.php`, and the `trim` of the body in `create`.
/// The pattern is `^@(NAME)((?:[\s\(\{])\s*([^\s].*)|$)`, and the body is the whole second group.
/// So a body retains a `(` or a `{` right after the name.
/// `tag_parts` returns the range of the name in `line` and the body, or `None` for a line that the pattern rejects.
pub(super) fn tag_parts(line: &Source) -> Option<SplitTag> {
    let text = line.text.as_str();
    let rest = text.strip_prefix('@')?;
    let name_len = rest.char_indices().find(|&(_, ch)| !is_name_char(ch)).map_or(rest.len(), |(at, _)| at);
    if name_len == 0 {
        return None;
    }
    let name_range = 1..1 + name_len;
    let after = &text[name_range.end..];
    let Some(first) = after.chars().next() else {
        return Some(SplitTag { name_range, body: Source::default() });
    };
    if !(first.is_whitespace() || first == '(' || first == '{') {
        return None;
    }
    // `([^\s].*)` needs a byte that is not a blank after the blanks.
    if after[first.len_utf8()..].trim_start().is_empty() {
        return None;
    }
    let body = trim(&slice(line, name_range.end..text.len()));
    Some(SplitTag { name_range, body })
}

/// Ports `removeSuperfluousStartingWhitespace` of `DescriptionFactory.php`.
/// Each line after the first loses as many bytes as the least indented of those lines that contain more than blanks.
pub(super) fn remove_indent(source: &Source) -> Source {
    let lines: Vec<Range<usize>> = line_ranges(&source.text);
    if lines.len() <= 1 {
        return source.clone();
    }
    let leading_trim_len = |range: &Range<usize>| {
        let line = &source.text[range.clone()];
        line.len() - line.trim_start_matches(is_trimmed_char).len()
    };
    let indent = lines[1..]
        .iter()
        .filter(|range| !source.text[(*range).clone()].bytes().all(is_trimmed))
        .map(leading_trim_len)
        .min()
        .unwrap_or(0);
    let mut out = Source::default();
    for (index, range) in lines.iter().enumerate() {
        if index > 0 {
            out.text.push('\n');
            out.places.push(None);
        }
        let from = if index == 0 { range.start } else { (range.start + indent).min(range.end) };
        // `substr` counts bytes, so a cut inside a character advances to the next character boundary.
        let from = (from..=range.end).find(|&at| source.text.is_char_boundary(at)).unwrap_or(range.end);
        copy(source, from..range.end, &mut out);
    }
    out
}

/// Returns the range of each line of `text`, split at `\n`.
fn line_ranges(text: &str) -> Vec<Range<usize>> {
    let mut ranges = Vec::new();
    let mut start = 0;
    for (at, _) in text.match_indices('\n') {
        ranges.push(start..at);
        start = at + 1;
    }
    ranges.push(start..text.len());
    ranges
}

/// This is one piece of a description that `lex` of `DescriptionFactory.php` returns.
pub(super) enum Piece {
    /// This variant contains text between inline tags, without the bytes of `{@}` and `{}` that the original removes.
    Text(Source),
    /// This variant represents an inline tag.
    /// It contains the whole match from `{` to `}` and the range of its content without the braces.
    Tag { whole: Source, content_range: Range<usize> },
}

/// Ports `lex` of `DescriptionFactory.php` with the replacements of `create`.
/// The pattern finds `{@` and a body of nested or unmatched opening braces up to a closing `}`.
/// `{@}` and `{@*}` are not inline tags.
/// PCRE backtracks into the nested braces of the body, and `Matcher` tries the ends in the order that PCRE tries them.
pub(super) fn lex(source: &Source) -> Vec<Piece> {
    let source = remove_indent(source);
    let text = source.text.as_bytes();
    let mut pieces = Vec::new();
    let mut from = 0;
    let mut at = 0;
    while at + 1 < text.len() {
        let opens = text[at] == b'{'
            && text[at + 1] == b'@'
            && !source.text[at + 1..].starts_with("@}")
            && !source.text[at + 1..].starts_with("@*}");
        let close = |_: &mut Matcher<'_>, end: usize| (text.get(end) == Some(&b'}')).then_some(end);
        let closing_offset = if opens { Matcher { text, steps: 0 }.group(at + 1, &mut { close }) } else { None };
        if let Some(closing_offset) = closing_offset {
            pieces.push(Piece::Text(escapes(&slice(&source, from..at))));
            pieces.push(Piece::Tag {
                whole: slice(&source, at..closing_offset + 1),
                content_range: 1..closing_offset - at,
            });
            at = closing_offset + 1;
            from = at;
        } else {
            at += 1;
        }
    }
    pieces.push(Piece::Text(escapes(&slice(&source, from..text.len()))));
    pieces
}

/// This is the number of steps after which `Matcher` stops, as PCRE stops at its limit of backtracks
/// (`pcre.backtrack_limit` of PHP).
const STEPS: usize = 100_000;

/// This struct matches the group `(\@[^{}]*(?:(?:\{(?1)?\}|\{)[^{}]*)*)` of `lex` with the backtracks of PCRE.
struct Matcher<'a> {
    text: &'a [u8],
    steps: usize,
}

type Rest<'r> = dyn FnMut(&mut Matcher<'_>, usize) -> Option<usize> + 'r;

impl Matcher<'_> {
    /// Returns the end of the run `[^{}]*` from `from`.
    fn plain(&self, from: usize) -> usize {
        from + self.text[from.min(self.text.len())..].iter().take_while(|&&byte| byte != b'{' && byte != b'}').count()
    }

    /// Matches the group at `at`, and passes each end that it can reach to `rest`, until `rest` accepts one.
    fn group(&mut self, at: usize, rest: &mut Rest<'_>) -> Option<usize> {
        if self.text.get(at) != Some(&b'@') {
            return None;
        }
        let from = self.plain(at + 1);
        self.repeat(from, rest)
    }

    /// Matches the greedy repetition `(?:(?:\{(?1)?\}|\{)[^{}]*)*` from `at`.
    /// It tries one more round first, and the end of the repetition last.
    fn repeat(&mut self, at: usize, rest: &mut Rest<'_>) -> Option<usize> {
        self.steps += 1;
        if self.steps > STEPS {
            return None;
        }
        if self.text.get(at) == Some(&b'{') {
            let text = self.text;
            let mut nested = |matcher: &mut Matcher<'_>, inner: usize| {
                if text.get(inner) == Some(&b'}') {
                    let from = matcher.plain(inner + 1);
                    matcher.repeat(from, rest)
                } else {
                    None
                }
            };
            if let Some(end) = self.group(at + 1, &mut nested) {
                return Some(end);
            }
            if self.text.get(at + 1) == Some(&b'}') {
                let from = self.plain(at + 2);
                if let Some(end) = self.repeat(from, rest) {
                    return Some(end);
                }
            }
            let from = self.plain(at + 1);
            if let Some(end) = self.repeat(from, rest) {
                return Some(end);
            }
        }
        rest(self, at)
    }
}

/// Returns `source` with `{@}` as `@` and `{}` as `}`, as `create` of `DescriptionFactory.php` replaces them.
fn escapes(source: &Source) -> Source {
    let mut out = Source::default();
    let mut at = 0;
    let text = source.text.as_str();
    while at < text.len() {
        if text[at..].starts_with("{@}") {
            copy(source, at + 1..at + 2, &mut out);
            at += 3;
        } else if text[at..].starts_with("{}") {
            copy(source, at + 1..at + 2, &mut out);
            at += 2;
        } else {
            let len = text[at..].chars().next().map_or(1, char::len_utf8);
            copy(source, at..at + len, &mut out);
            at += len;
        }
    }
    out
}

/// Ports `TagWithType::extractTypeFromBody`.
/// The type runs to the first blank outside brackets.
/// `description_start_after_type` returns the start of the description, or `None` where the brackets do not balance.
/// Unbalanced brackets cause the original to throw.
pub(super) fn description_start_after_type(body: &str) -> Option<usize> {
    let mut depth: i64 = 0;
    let mut end = body.len();
    for (at, ch) in body.char_indices() {
        if depth == 0 && is_trimmed_char(ch) {
            end = at;
            break;
        }
        match ch {
            '<' | '(' | '[' | '{' => depth += 1,
            '>' | ')' | ']' | '}' => depth -= 1,
            _ => {}
        }
    }
    (depth == 0).then(|| end + trimmed_range(&body[end..]).start)
}

/// Returns the start of the description after the first run of blanks in `body`, or `None` when the body has no second
/// part.
/// `preg_split('/\s+/', $body, 2)` splits the body so.
/// `See`, `Link`, `Uses` and `Covers` split their bodies so.
pub(super) fn description_start_after_reference(body: &str) -> Option<usize> {
    let first = body.find(char::is_whitespace)?;
    let rest = &body[first..];
    let blanks = rest.len() - rest.trim_start().len();
    Some(first + blanks)
}

/// This enum specifies whether a reference tag accepts only an FQSEN or also a URL.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ReferenceSyntax {
    FqsenOrUrl,
    FqsenOnly,
}

/// Reports whether `reference` is valid where `See`, `Uses` and `Covers` read an FQSEN.
/// `See` accepts a URL first (`\w://\w`).
/// `resolveFqsen` resolves the part before the first `::`, and the pattern of `Fqsen` of `reflection-common` 2.2.0
/// checks it.
/// Then the pattern checks the resolved name with the part between the first `::` and any second `::`.
/// `FqsenResolver` of `type-resolver` 1.12.0 places a `\` before a name that has none.
pub(super) fn is_reference(reference: &str, syntax: ReferenceSyntax) -> bool {
    if syntax == ReferenceSyntax::FqsenOrUrl && URL.is_match(reference) {
        return true;
    }
    let mut parts = reference.split("::");
    let first = parts.next().unwrap_or_default();
    let resolved = if first.starts_with('\\') { first.to_string() } else { format!("\\{first}") };
    if !FQSEN.is_match(resolved.as_bytes()) {
        return false;
    }
    parts.next().is_none_or(|second| FQSEN.is_match(format!("{resolved}::{second}").as_bytes()))
}

static URL: LazyLock<regex::Regex> = LazyLock::new(|| crate::compile_regex(r"\w://\w"));

/// This is the pattern of `Fqsen::__construct` of `reflection-common` 2.2.0, which reads bytes, so `\x7f-\xff` is any
/// byte of a character past ASCII.
static FQSEN: LazyLock<regex::bytes::Regex> = LazyLock::new(|| {
    crate::compile_bytes_regex(
        r"(?-u)^\\([a-zA-Z_\x7f-\xff][a-zA-Z0-9_\x7f-\xff\\]*)?(?:[:]{2}\$?([a-zA-Z_\x7f-\xff][a-zA-Z0-9_\x7f-\xff]*))?(?:\(\))?$",
    )
});

/// This is `REGEX_VECTOR` of `Since.php`, `Version.php` and `Deprecated.php`, with the rest of the pattern of their
/// `create`: `^(VECTOR)\s*(.+)?$` with the flags `s`, `u` and `x`.
static VECTOR: LazyLock<fancy_regex::Regex> =
    LazyLock::new(|| crate::compile_fancy_regex(r"(?s)^(\d\S*|[^\s\:]+\:\s*\$[^\$]+\$)\s*(.+)?$"));

/// Returns the start of the description of `@since`, `@version` or `@deprecated` after a version, or `None` when the
/// body has no version.
/// A body with no text has no version and no description.
pub(super) fn description_start_after_version(body: &str) -> Option<usize> {
    let captures = VECTOR.captures(body).ok().flatten()?;
    Some(captures.get(2).map_or(body.len(), |description| description.start()))
}

/// Reports whether `Author::create` accepts `body`: `^([^\<]*)(?:\<([^\>]*)\>)?$`.
pub(super) fn is_author(body: &str) -> bool {
    AUTHOR.is_match(body)
}

static AUTHOR: LazyLock<regex::Regex> = LazyLock::new(|| crate::compile_regex(r"\A[^<]*(?:<[^>]*>)?\z"));

/// Returns the start of the description of `@source`: `^([1-9]\d*)\s*(?:((?1))\s+)?(.*)$` with the flag `s`.
/// A body that does not start with a line number is all description.
pub(super) fn source_description_start(body: &str) -> usize {
    SOURCE.captures(body).and_then(|captures| captures.get(1)).map_or(0, |part| part.start())
}

static SOURCE: LazyLock<regex::Regex> =
    LazyLock::new(|| crate::compile_regex(r"(?s)\A[1-9][0-9]*\s*(?:[1-9][0-9]*\s+)?(.*)\z"));

/// Returns the start of the description of `@example` as `Example::create` reads `body`.
/// `example_description_start` returns `None` when `Example::create` rejects `body`.
/// The location is a quoted path or a word, and then a line number and a count of lines can follow.
pub(super) fn example_description_start(body: &str) -> Option<usize> {
    let captures = EXAMPLE.captures(body)?;
    let Some(rest) = captures.get(1) else {
        return Some(body.len());
    };
    let numbers = EXAMPLE_LINES.captures(rest.as_str()).and_then(|lines| lines.get(1));
    Some(rest.start() + numbers.map_or(0, |description| description.start()))
}

static EXAMPLE: LazyLock<regex::Regex> =
    LazyLock::new(|| crate::compile_regex(r#"(?s)\A\s*(?:"[^"]+"|\S+)(?:\s+(.*))?\z"#));

static EXAMPLE_LINES: LazyLock<regex::Regex> =
    LazyLock::new(|| crate::compile_regex(r"(?s)\A[1-9][0-9]*(?:\s+[1-9][0-9]*\s*)?(.*)\z"));
