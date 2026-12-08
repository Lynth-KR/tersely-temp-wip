// SPDX-License-Identifier: MIT
//! This module checks the Java syntax of a reference as `ReferenceParser.parse` does, in
//! `jdk.compiler/com/sun/tools/javac/parser/ReferenceParser.java`.
//!
//! javac cuts the signature at its `/`, `#` and `(`, and gives each piece to its Java parser.
//! The module goes to `qualident`, the type to `parseType`, the member to `ident`, and each parameter to `parseType`.
//! This port has a small grammar for the same pieces.
//! So the port rejects a reference that javac rejects.
//! The tag that holds it is then an error in the parse, as `DocCommentParser.reference` throws the exception.

use super::parser::{is_java_identifier_part, is_java_identifier_start};

/// This enum is `ReferenceParser.Mode`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Mode {
    Disallowed,
    Optional,
    Required,
}

/// These keywords and literals of Java (JLS 3.8 and 3.9) are no identifier for `ident()`.
const KEYWORDS: &[&str] = &[
    "abstract",
    "assert",
    "boolean",
    "break",
    "byte",
    "case",
    "catch",
    "char",
    "class",
    "const",
    "continue",
    "default",
    "do",
    "double",
    "else",
    "enum",
    "extends",
    "final",
    "finally",
    "float",
    "for",
    "goto",
    "if",
    "implements",
    "import",
    "instanceof",
    "int",
    "interface",
    "long",
    "native",
    "new",
    "package",
    "private",
    "protected",
    "public",
    "return",
    "short",
    "static",
    "strictfp",
    "super",
    "switch",
    "synchronized",
    "this",
    "throw",
    "throws",
    "transient",
    "try",
    "void",
    "volatile",
    "while",
    "true",
    "false",
    "null",
    "_",
];

const PRIMITIVES: &[&str] = &["boolean", "byte", "char", "short", "int", "long", "float", "double", "void"];

#[derive(Clone, PartialEq, Eq)]
enum Token {
    Identifier(String),
    Punctuation(char),
}

/// Splits `text` into the tokens of the Java parser, or gives `None` where a character is not a token of a type.
fn tokens_of(text: &str) -> Option<Vec<Token>> {
    let chars: Vec<char> = text.chars().collect();
    let mut tokens = Vec::new();
    let mut at = 0;
    while at < chars.len() {
        let ch = chars[at];
        if super::parser::is_whitespace(ch) {
            at += 1;
        } else if is_java_identifier_start(ch) {
            let start = at;
            while at < chars.len() && is_java_identifier_part(chars[at]) {
                at += 1;
            }
            tokens.push(Token::Identifier(chars[start..at].iter().collect()));
        } else if matches!(ch, '.' | ',' | '<' | '>' | '[' | ']' | '?') {
            tokens.push(Token::Punctuation(ch));
            at += 1;
        } else {
            return None;
        }
    }
    Some(tokens)
}

struct Cursor {
    tokens: Vec<Token>,
    at: usize,
}

impl Cursor {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.at)
    }

    fn eat(&mut self, ch: char) -> bool {
        if self.peek() == Some(&Token::Punctuation(ch)) {
            self.at += 1;
            true
        } else {
            false
        }
    }

    fn eat_word(&mut self, word: &str) -> bool {
        if matches!(self.peek(), Some(Token::Identifier(name)) if name == word) {
            self.at += 1;
            true
        } else {
            false
        }
    }

    /// Ports `ident()`, which takes an identifier that is no keyword.
    fn identifier(&mut self) -> bool {
        if let Some(Token::Identifier(name)) = self.peek()
            && !KEYWORDS.contains(&name.as_str())
        {
            self.at += 1;
            return true;
        }
        false
    }

    fn done(&self) -> bool {
        self.at == self.tokens.len()
    }

    /// Ports `parseType()`, which takes a primitive type or a name with type arguments, and the brackets of an array.
    fn parse_type(&mut self) -> bool {
        let primitive = matches!(self.peek(), Some(Token::Identifier(name)) if PRIMITIVES.contains(&name.as_str()));
        if primitive {
            self.at += 1;
        } else {
            if !self.identifier() {
                return false;
            }
            loop {
                if self.eat('<') && !self.type_arguments() {
                    return false;
                }
                let before = self.at;
                if self.eat('.') {
                    if !self.identifier() {
                        self.at = before;
                        return false;
                    }
                } else {
                    break;
                }
            }
        }
        while self.eat('[') {
            if !self.eat(']') {
                return false;
            }
        }
        true
    }

    /// The type arguments after a `<`, up to the `>`.
    fn type_arguments(&mut self) -> bool {
        if self.eat('>') {
            return true;
        }
        loop {
            let ok = if self.eat('?') {
                !(self.eat_word("extends") || self.eat_word("super")) || self.parse_type()
            } else {
                self.parse_type()
            };
            if !ok {
                return false;
            }
            if !self.eat(',') {
                break;
            }
        }
        self.eat('>')
    }
}

fn parse_module(text: &str) -> bool {
    let Some(tokens) = tokens_of(text) else {
        return false;
    };
    let mut cursor = Cursor { tokens, at: 0 };
    if !cursor.identifier() {
        return false;
    }
    while cursor.eat('.') {
        if !cursor.identifier() {
            return false;
        }
    }
    cursor.done()
}

fn parse_type(text: &str) -> bool {
    let Some(tokens) = tokens_of(text) else {
        return false;
    };
    let mut cursor = Cursor { tokens, at: 0 };
    cursor.parse_type() && cursor.done()
}

fn parse_member(text: &str) -> bool {
    let Some(tokens) = tokens_of(text) else {
        return false;
    };
    let mut cursor = Cursor { tokens, at: 0 };
    cursor.identifier() && cursor.done()
}

fn parse_params(text: &str) -> bool {
    if text.chars().all(super::parser::is_whitespace) {
        return true;
    }
    let Some(tokens) = tokens_of(&text.replace("...", "[]")) else {
        return false;
    };
    let mut cursor = Cursor { tokens, at: 0 };
    loop {
        if !cursor.parse_type() {
            return false;
        }
        // A parameter can have a name.
        cursor.identifier();
        if !cursor.eat(',') {
            break;
        }
    }
    cursor.done()
}

/// Returns the index of the first `needle` in `chars` from `from`, or `None`.
fn index_of(chars: &[char], needle: char, from: usize) -> Option<usize> {
    chars.get(from..)?.iter().position(|&ch| ch == needle).map(|at| at + from)
}

fn slice(chars: &[char], start: usize, end: usize) -> String {
    chars.get(start..end).map_or_else(String::new, |part| part.iter().collect())
}

/// Reports whether `sig` is a reference that `ReferenceParser.parse` accepts under `mode`.
pub(super) fn is_valid(sig: &str, mode: Mode) -> bool {
    let chars: Vec<char> = sig.chars().collect();
    let len = chars.len();
    let slash = index_of(&chars, '/', 0);
    let after_slash = slash.map_or(0, |at| at + 1);
    let hash = index_of(&chars, '#', after_slash);
    let after_hash = hash.map_or(0, |at| at + 1);
    let search_from = slash.max(hash).map_or(0, |at| at + 1);
    let lparen = index_of(&chars, '(', search_from);
    match slash {
        Some(0) => return false,
        Some(at) if !parse_module(&slice(&chars, 0, at)) => return false,
        _ => {}
    }
    if slash.is_some() && len == after_slash {
        // Only the module.
    } else if let Some(hash) = hash {
        if mode == Mode::Disallowed {
            return false;
        }
        if hash != after_slash && !parse_type(&slice(&chars, after_slash, hash)) {
            return false;
        }
        if chars.get(after_hash) == Some(&'#') {
            // A hash followed by a hash is a literal URL fragment.
            if mode != Mode::Optional {
                return false;
            }
        } else if !parse_member(&slice(&chars, after_hash, lparen.unwrap_or(len))) {
            return false;
        }
    } else if lparen.is_none() && mode != Mode::Required {
        if !parse_type(&slice(&chars, after_slash, len)) {
            return false;
        }
    } else {
        if mode == Mode::Disallowed {
            return false;
        }
        if !parse_member(&slice(&chars, after_slash, lparen.unwrap_or(len))) {
            return false;
        }
    }
    if let Some(lparen) = lparen {
        let rparen = index_of(&chars, ')', lparen);
        if rparen != len.checked_sub(1) {
            return false;
        }
        if !parse_params(&slice(&chars, lparen + 1, rparen.unwrap_or(len))) {
            return false;
        }
    }
    true
}
