// SPDX-License-Identifier: MIT AND BSD-3-Clause
//! This module reads the string literal of an import path as `strconv.Unquote` of Go 1.27.4 does.
//!
//! `go/doc` skips the import whose literal `Unquote` rejects (`go/doc/reader.go:578-602`).
//! So the reader rejects the same literals and produces the same value for the others.

/// Returns the value of the Go string literal `literal`, or `None` where `strconv.Unquote` returns an error.
/// A byte of the value that is not UTF-8 (from `\x80`) becomes U+FFFD, where the tool retains the byte.
/// An import path with such a byte matches no doc link, because a valid import path has none.
/// This function ports `Unquote` and `unquote` in `strconv/quote.go:379-496`.
pub(super) fn unquote(literal: &str) -> Option<String> {
    let bytes = literal.as_bytes();
    let quote = *bytes.first()?;
    // `end` is the position after the first closing quotation mark, as `index(in[1:], quote)` of Go finds it.
    // If an escape contains a quotation mark, that position is wrong.
    let end = bytes[1..].iter().position(|&b| b == quote)? + 2;
    let (out, rest) = match quote {
        b'`' => {
            // A raw string drops each carriage return, and `Unquote` does not check its UTF-8.
            let inner = bytes[1..end - 1].iter().copied().filter(|&b| b != b'\r').collect();
            (inner, &bytes[end..])
        }
        b'"' | b'\'' => unquote_quoted(bytes, quote, end)?,
        _ => return None,
    };
    // `Unquote` treats a literal with text after its closing quotation mark as an error.
    if !rest.is_empty() {
        return None;
    }
    Some(String::from_utf8_lossy(&out).into_owned())
}

/// Returns the value of the quoted literal at the start of `bytes` and the bytes after it.
fn unquote_quoted(bytes: &[u8], quote: u8, end: usize) -> Option<(Vec<u8>, &[u8])> {
    // `unquote` of Go tries this path first (`strconv/quote.go:428-445`).
    // A literal with no escape and no line feed is valid when its text is valid UTF-8.
    let head = &bytes[..end];
    if !head.contains(&b'\\') && !head.contains(&b'\n') {
        let inner = &bytes[1..end - 1];
        let valid = match std::str::from_utf8(inner) {
            Ok(_) if quote == b'"' => true,
            // A character literal contains one character, or none.
            Ok(text) => text.chars().count() <= 1,
            Err(_) => false,
        };
        if valid {
            return Some((inner.to_vec(), &bytes[end..]));
        }
    }
    let mut out = Vec::new();
    let mut at = 1;
    while at < bytes.len() && bytes[at] != quote {
        let (value, multibyte, size) = unquote_char(&bytes[at..], quote)?;
        // `unquote` rejects an unescaped line feed, which `UnquoteChar` accepts.
        if bytes[at] == b'\n' {
            return None;
        }
        at += size;
        if value < 0x80 || !multibyte {
            out.push(u8::try_from(value).ok()?);
        } else {
            let mut buf = [0u8; 4];
            out.extend_from_slice(char::from_u32(value)?.encode_utf8(&mut buf).as_bytes());
        }
        // A character literal is one character.
        if quote == b'\'' {
            break;
        }
    }
    if bytes.get(at) != Some(&quote) {
        return None;
    }
    Some((out, &bytes[at + 1..]))
}

/// Returns the value of the character at the start of `s`, whether it is multibyte, and its length in bytes.
/// This function ports `UnquoteChar` in `strconv/quote.go:255-364`.
fn unquote_char(s: &[u8], quote: u8) -> Option<(u32, bool, usize)> {
    let first = *s.first()?;
    if first == quote && (quote == b'\'' || quote == b'"') {
        return None;
    }
    if first >= 0x80 {
        // The literal is a `&str` and `s` starts at a character, so the first byte indicates its width.
        let width = match first {
            0xc0..=0xdf => 2,
            0xe0..=0xef => 3,
            _ => 4,
        };
        let ch = std::str::from_utf8(s.get(..width)?).ok()?.chars().next()?;
        return Some((u32::from(ch), true, ch.len_utf8()));
    }
    if first != b'\\' {
        return Some((u32::from(first), false, 1));
    }
    let escape = *s.get(1)?;
    let rest = &s[2..];
    let simple = |value: u8| Some((u32::from(value), false, 2));
    match escape {
        b'a' => simple(0x07),
        b'b' => simple(0x08),
        b'f' => simple(0x0c),
        b'n' => simple(b'\n'),
        b'r' => simple(b'\r'),
        b't' => simple(b'\t'),
        b'v' => simple(0x0b),
        b'x' | b'u' | b'U' => {
            let digits = match escape {
                b'x' => 2,
                b'u' => 4,
                _ => 8,
            };
            if rest.len() < digits {
                return None;
            }
            let mut value: u32 = 0;
            for &digit in &rest[..digits] {
                // `v<<4 | x` of Go wraps in 32 bits.
                value = value.wrapping_shl(4) | char::from(digit).to_digit(16)?;
            }
            if escape == b'x' {
                // This is a single byte, which is not UTF-8 when it is 0x80 or more.
                return Some((value, false, 2 + digits));
            }
            // `utf8.ValidRune` rejects surrogates and values above U+10FFFF.
            char::from_u32(value)?;
            Some((value, true, 2 + digits))
        }
        b'0'..=b'7' => {
            if rest.len() < 2 {
                return None;
            }
            let mut value = u32::from(escape - b'0');
            for &digit in &rest[..2] {
                if !(b'0'..=b'7').contains(&digit) {
                    return None;
                }
                value = (value << 3) | u32::from(digit - b'0');
            }
            if value > 255 {
                return None;
            }
            Some((value, false, 4))
        }
        b'\\' => simple(b'\\'),
        b'\'' | b'"' => {
            if escape != quote {
                return None;
            }
            simple(escape)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::unquote;

    #[test]
    fn follows_strconv_unquote() {
        // Each row records a run of `strconv.Unquote` in go1.27.4.
        let cases: [(&str, Option<&str>); 22] = [
            ("\"a/b\"", Some("a/b")),
            ("`a\r/b`", Some("a/b")),
            ("`a\\b`", Some("a\\b")),
            (r#""a\x2fb""#, Some("a/b")),
            (r#""a/b""#, Some("a/b")),
            (r#""a\U0000002fb""#, Some("a/b")),
            (r#""a\057b""#, Some("a/b")),
            (r#""a\400b""#, None),
            (r#""c\x+1d""#, None),
            (r#""c\x1""#, None),
            (r#""c\ud800""#, None),
            (r#""c\U00110000""#, None),
            (r#""c\q""#, None),
            (r#""c\'""#, None),
            (r#""a\"b""#, Some("a\"b")),
            ("\"a\nb\"", None),
            ("\"a\\\nb\"", None),
            ("'a'", Some("a")),
            ("''", Some("")),
            ("'ab'", None),
            ("\"a\" b", None),
            ("x", None),
        ];
        for (literal, expected) in cases {
            assert_eq!(unquote(literal).as_deref(), expected, "{literal:?}");
        }
        assert_eq!(unquote(r#""e\x80f""#).as_deref(), Some("e\u{fffd}f"));
    }
}
