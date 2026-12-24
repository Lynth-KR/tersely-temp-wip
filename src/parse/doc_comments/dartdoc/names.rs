// SPDX-License-Identifier: MIT AND BSD-3-Clause
//! This module reads the two parts of a doc comment of Dart that follow the grammar of Dart.
//! They are the name of a reference in brackets and the import directive of `@docImport`.
//!
//! The scanner recognizes the tokens of `_fe_analyzer_shared` 111.0.0 that those parts need.
//! A character that the scanner of Dart rejects causes the scan to fail, as `scanString` then reports an error.
//!
//! This file ports code of the analyzer of Dart (BSD 3-Clause License), and Tersely changed it.

use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TokenKind {
    /// This token is an identifier or a keyword.
    Word,
    Str,
    /// This token is a `.` alone.
    Period,
    /// This token is any other punctuation, or a number.
    Symbol,
}

#[derive(Clone, Debug)]
struct Token {
    kind: TokenKind,
    range: Range<usize>,
}

/// This enum specifies whether a Dart string literal is raw or interprets escapes and interpolations.
#[derive(Clone, Copy, PartialEq, Eq)]
enum StringKind {
    Raw,
    Escaped,
}

/// These are the reserved words of `Keyword` in `token.dart` of `_fe_analyzer_shared` 111.0.0.
/// A built-in identifier and a pseudo keyword are identifiers there (`KeywordToken.isIdentifier`).
const RESERVED: [&str; 33] = [
    "assert", "break", "case", "catch", "class", "const", "continue", "default", "do", "else", "enum", "extends",
    "false", "final", "finally", "for", "if", "in", "is", "new", "null", "rethrow", "return", "super", "switch",
    "this", "throw", "true", "try", "var", "void", "while", "with",
];

/// These are the operators of `TokenType` in `token.dart` with `isUserDefinableOperator`.
const USER_DEFINABLE: [&str; 20] =
    ["&", "|", "^", "==", ">", ">=", ">>", ">>>", "[]", "[]=", "<", "<=", "<<", "-", "%", "+", "/", "*", "~", "~/"];

/// These are the punctuation tokens of Dart, the longest first, so that a scan selects the longest one at its place.
const PUNCTUATION: &[&str] = &[
    ">>>=", "...?", "...", "?..", "??=", "~/=", "<<=", ">>=", ">>>", "[]=", "&&=", "||=", "==", "!=", "<=", ">=", "<<",
    ">>", "&&", "||", "++", "--", "+=", "-=", "*=", "/=", "%=", "&=", "|=", "^=", "=>", "??", "?.", "..", "[]", "~/",
    "+", "-", "*", "/", "%", "&", "|", "^", "~", "!", "=", "<", ">", "?", ":", ";", ",", "(", ")", "[", "]",
];

/// These are the punctuation tokens of one character that `PUNCTUATION` omits.
const SINGLE: [char; 4] = ['{', '}', '@', '#'];

/// Returns the tokens of `text`, or `None` where the scanner of Dart reports an error.
/// It skips whitespace and comments, as the scanner produces no token for them.
fn scan(text: &str) -> Option<Vec<Token>> {
    let bytes = text.as_bytes();
    let mut tokens = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        let byte = bytes[at];
        let start = at;
        if matches!(byte, b' ' | b'\t' | b'\n' | b'\r') {
            at += 1;
            continue;
        }
        if text[at..].starts_with("//") {
            at = text[at..].find('\n').map_or(bytes.len(), |end| at + end);
            continue;
        }
        if text[at..].starts_with("/*") {
            at = block_comment_end(text, at)?;
            continue;
        }
        if byte == b'r' && matches!(bytes.get(at + 1), Some(b'\'' | b'"')) {
            at = string_end(text, at + 1, StringKind::Raw)?;
            tokens.push(Token { kind: TokenKind::Str, range: start..at });
            continue;
        }
        if byte.is_ascii_alphabetic() || matches!(byte, b'_' | b'$') {
            while at < bytes.len() && (bytes[at].is_ascii_alphanumeric() || matches!(bytes[at], b'_' | b'$')) {
                at += 1;
            }
            tokens.push(Token { kind: TokenKind::Word, range: start..at });
            continue;
        }
        if matches!(byte, b'\'' | b'"') {
            at = string_end(text, at, StringKind::Escaped)?;
            tokens.push(Token { kind: TokenKind::Str, range: start..at });
            continue;
        }
        if byte.is_ascii_digit() || (byte == b'.' && bytes.get(at + 1).is_some_and(u8::is_ascii_digit)) {
            at += 1;
            while at < bytes.len() && (bytes[at].is_ascii_alphanumeric() || bytes[at] == b'.') {
                at += 1;
            }
            tokens.push(Token { kind: TokenKind::Symbol, range: start..at });
            continue;
        }
        if let Some(punctuation) = PUNCTUATION.iter().find(|punctuation| text[at..].starts_with(**punctuation)) {
            at += punctuation.len();
            let kind = if *punctuation == "." { TokenKind::Period } else { TokenKind::Symbol };
            tokens.push(Token { kind, range: start..at });
            continue;
        }
        if byte == b'.' {
            at += 1;
            tokens.push(Token { kind: TokenKind::Period, range: start..at });
            continue;
        }
        if SINGLE.contains(&char::from(byte)) {
            at += 1;
            tokens.push(Token { kind: TokenKind::Symbol, range: start..at });
            continue;
        }
        return None;
    }
    Some(tokens)
}

/// Returns the end of the block comment that starts at `start` of `text`, or `None` when nothing closes it.
/// A block comment of Dart nests.
fn block_comment_end(text: &str, start: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut at = start;
    while at < text.len() {
        if text[at..].starts_with("/*") {
            depth += 1;
            at += 2;
        } else if text[at..].starts_with("*/") {
            depth -= 1;
            at += 2;
            if depth == 0 {
                return Some(at);
            }
        } else {
            at += text[at..].chars().next().map_or(1, char::len_utf8);
        }
    }
    None
}

/// Returns the end of the string literal whose first quotation mark is at `quote` of `text`, or `None` when nothing
/// closes it.
/// A raw string has no escape.
/// The scanner of Dart reads an interpolation `${…}` as tokens, so a brace inside it closes no string.
fn string_end(text: &str, quote: usize, kind: StringKind) -> Option<usize> {
    let mark = &text[quote..=quote];
    let is_triple_quoted = text[quote..].starts_with(&mark.repeat(3));
    let close = if is_triple_quoted { mark.repeat(3) } else { mark.to_string() };
    let mut at = quote + close.len();
    let mut depth = 0usize;
    while at < text.len() {
        let rest = &text[at..];
        if depth == 0 && rest.starts_with(close.as_str()) {
            return Some(at + close.len());
        }
        if !is_triple_quoted && depth == 0 && rest.starts_with('\n') {
            return None;
        }
        if kind == StringKind::Escaped && rest.starts_with('\\') {
            at += 1 + rest[1..].chars().next().map_or(0, char::len_utf8);
            continue;
        }
        if kind == StringKind::Escaped && rest.starts_with("${") {
            depth += 1;
            at += 2;
            continue;
        }
        if depth > 0 && rest.starts_with('}') {
            depth -= 1;
        }
        at += rest.chars().next().map_or(1, char::len_utf8);
    }
    None
}

/// Reports whether the text of a reference in brackets, `label`, is a name of Dart, which can have type arguments.
///
/// The analyzer accepts no type arguments, but dartdoc 9.0.11 reads them after each identifier (`_parseTypeVariables`
/// in `lib/src/comment_references/parser.dart`).
/// It asks an author to write a generic type in brackets, because its parser of Markdown reads `<int>` as a tag.
pub(super) fn is_reference(label: &str) -> bool {
    is_name(label) || strip_type_arguments(label).is_some_and(|name| is_name(&name))
}

/// Returns `label` without its type arguments.
/// If it contains none, or if a `<` after an identifier has no `>`, the result is `None`.
///
/// They are each pair of angle brackets that directly follows an identifier, as `_matchBraces` of dartdoc pairs them.
fn strip_type_arguments(label: &str) -> Option<String> {
    let mut name = String::with_capacity(label.len());
    let mut depth = 0_usize;
    for ch in label.chars() {
        match ch {
            '<' if depth > 0 || name.ends_with(|last: char| last.is_ascii_alphanumeric() || "_$".contains(last)) => {
                depth += 1;
            }
            '>' if depth > 0 => depth -= 1,
            _ if depth == 0 => name.push(ch),
            _ => {}
        }
    }
    (depth == 0 && name.len() < label.len()).then_some(name)
}

/// Reports whether `label` is a name without type arguments.
/// It follows `_parseOneCommentReference` in `doc_comment_builder.dart` of analyzer 14.7.0.
/// A name is up to three identifiers that `.` joins, or an operator after up to two identifiers.
/// A second or third identifier can be `new`, and `operator` can precede the operator.
/// `_parseOneCommentReference` inserts a synthetic identifier at EOF.
/// So text with no tokens or text ending after a `.` is a name too.
fn is_name(label: &str) -> bool {
    let Some(tokens) = scan(label) else {
        return false;
    };
    let word = |at: usize| {
        tokens.get(at).filter(|token| token.kind == TokenKind::Word).map(|token| &label[token.range.clone()])
    };
    let is_identifier = |at: usize| word(at).is_some_and(|word| !RESERVED.contains(&word));
    let is_period = |at: usize| tokens.get(at).is_some_and(|token| token.kind == TokenKind::Period);
    let is_end = |at: usize| at >= tokens.len();
    let mut at = 0;
    let mut has_period = false;
    if is_identifier(0) && is_period(1) {
        at = 2;
        if is_identifier(2) && is_period(3) {
            at = 4;
        }
        has_period = true;
    }
    if is_end(at) {
        return true;
    }
    // `new` after `.` names an unnamed constructor.
    let is_last_name = |at: usize| is_identifier(at) || (has_period && word(at) == Some("new"));
    let has_operator_keyword = word(at) == Some("operator");
    let operator_index = if has_operator_keyword { at + 1 } else { at };
    let is_user_definable = tokens
        .get(operator_index)
        .is_some_and(|token| token.kind == TokenKind::Symbol && USER_DEFINABLE.contains(&&label[token.range.clone()]));
    if is_user_definable {
        return is_end(operator_index + 1);
    }
    is_end(at + 1) && is_last_name(at)
}

/// Returns the length of the import directive at the start of `text`, the text after `@docImport` and its blanks.
/// It follows the grammar of an import directive in `parseImport` of `parser_impl.dart` of `_fe_analyzer_shared`
/// 111.0.0.
/// `_parseDocImport` of analyzer 14.7.0 runs that parser on `import` and the rest of the line:
///
/// `uri ('if' '(' dottedName ('==' string)? ')' uri)* ('deferred'? 'as' identifier)? combinator* ';'`
///
/// The directive ends after its `;`, or after the last token that the grammar accepts where the `;` is missing.
/// It returns `None` when no string opens `text`, so the text contains no import.
/// The parser recovers from other errors in ways that this function does not follow.
/// No `@docImport` of the 695 Dart files of the corpus has such an error.
pub(super) fn import_len(text: &str) -> Option<usize> {
    let line = text.find('\n').map_or(text, |end| &text[..end]);
    let tokens = scan_prefix(line);
    let word = |at: usize| {
        tokens.get(at).filter(|token| token.kind == TokenKind::Word).map(|token| &line[token.range.clone()])
    };
    let is_symbol = |at: usize, what: &str| {
        tokens.get(at).is_some_and(|token| token.kind != TokenKind::Word && &line[token.range.clone()] == what)
    };
    let string_count = |at: usize| tokens[at..].iter().take_while(|token| token.kind == TokenKind::Str).count();
    let first_string_count = string_count(0);
    if first_string_count == 0 {
        return None;
    }
    let mut at = first_string_count;
    let mut end = tokens[at - 1].range.end;
    while word(at) == Some("if") && is_symbol(at + 1, "(") {
        let mut next = at + 2;
        if word(next).is_none() {
            break;
        }
        next += 1;
        while is_symbol(next, ".") && word(next + 1).is_some() {
            next += 2;
        }
        if is_symbol(next, "==") && string_count(next + 1) > 0 {
            next += 1 + string_count(next + 1);
        }
        if !is_symbol(next, ")") || string_count(next + 1) == 0 {
            break;
        }
        next += 1 + string_count(next + 1);
        at = next;
        end = tokens[at - 1].range.end;
    }
    if word(at) == Some("deferred") && word(at + 1) == Some("as") && word(at + 2).is_some() {
        at += 3;
        end = tokens[at - 1].range.end;
    } else if word(at) == Some("as") && word(at + 1).is_some() {
        at += 2;
        end = tokens[at - 1].range.end;
    }
    while matches!(word(at), Some("show" | "hide")) && word(at + 1).is_some() {
        at += 2;
        while is_symbol(at, ",") && word(at + 1).is_some() {
            at += 2;
        }
        end = tokens[at - 1].range.end;
    }
    if is_symbol(at, ";") {
        end = tokens[at].range.end;
    }
    Some(end)
}

/// Returns the tokens of `text` up to the first character that the scanner of Dart rejects.
fn scan_prefix(text: &str) -> Vec<Token> {
    let mut end = text.len();
    loop {
        if let Some(tokens) = scan(&text[..end]) {
            return tokens;
        }
        // The scan fails at some character, so a shorter prefix that ends before it scans.
        match text[..end].char_indices().next_back() {
            Some((at, _)) if at > 0 => end = at,
            _ => return Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reference_is_a_name_of_up_to_three_identifiers_or_an_operator() {
        for name in [
            "foo",
            "Foo.bar",
            "lib.Foo.bar",
            "Foo.new",
            "Foo.",
            "operator +",
            "Foo.operator ==",
            "==",
            "-",
            "~/",
            "lib.Foo.<",
            "get",
            "dynamic",
            "await",
            " Foo . bar ",
            "Foo /* a comment */",
            "\u{24}x",
            "Animation<double>",
            "Map<String, List<int>>",
            "Tween<Color>.lerp",
        ] {
            assert!(is_reference(name), "{name:?}");
        }
        for text in [
            "the docs",
            "List<int",
            "a <b>",
            "<int>",
            "List<int> of names",
            "1",
            "a.b.c.d",
            "this",
            "new",
            "Foo.bar baz",
            "!",
            "-=",
            "Foo(x)",
            "caf\u{e9}",
            "'x'",
            "`x`",
            "x y",
            "a.1",
        ] {
            assert!(!is_reference(text), "{text:?}");
        }
    }

    #[test]
    fn an_import_ends_after_its_semicolon_or_its_last_token() {
        fn len(text: &str) -> Option<&str> {
            import_len(text).map(|end| &text[..end])
        }
        assert_eq!(len("'dart:math';"), Some("'dart:math';"));
        assert_eq!(len("'package:a/b.dart' show A, B; text"), Some("'package:a/b.dart' show A, B;"));
        assert_eq!(len("'a.dart' deferred as a hide X;"), Some("'a.dart' deferred as a hide X;"));
        assert_eq!(
            len("'a.dart' if (dart.library.io) 'b.dart' as c;"),
            Some("'a.dart' if (dart.library.io) 'b.dart' as c;")
        );
        assert_eq!(len("r'a' \"b\";"), Some("r'a' \"b\";"));
        assert_eq!(len("'a.dart' and more"), Some("'a.dart'"));
        assert_eq!(len("'a.dart'\nnext line;"), Some("'a.dart'"));
        assert_eq!(len("dart:math;"), None);
        assert_eq!(len("'open"), None);
    }
}
