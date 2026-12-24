// SPDX-License-Identifier: MIT
//! This module decodes the references of XML text.
//! They are the five names of XML and the numeric references.
//!
//! The lexer of Roslyn decodes these in the text of an element and in the value of an attribute (`ScanXmlEntity` in
//! `Lexer.cs`).
//! Any other name is an error there, as `csc` 4.8 shows with CS1570.
//! `roxmltree` rejects such a name before this module reads the text, so `&nbsp;` never reaches it.

/// Returns the character that the reference `source` represents, or `None` when the name is unknown or the number is
/// not a Unicode scalar value.
/// `roxmltree` rejects XML-forbidden scalar values before `decode` runs.
/// `source` runs from its `&` to its `;`.
/// A numeric reference produces its code point: decimal digits after `&#`, or hexadecimal digits after `&#x`.
/// The lexer of Roslyn accepts only the lowercase `x`, and `roxmltree` rejects `&#X41;` before this function reads it.
/// A number that is not a code point produces `None`, and the reference stays as written.
/// `roxmltree` 0.21.2 reads `&#x110000;`, `&#xD800;` and `&#xDFFF;` as `U+FFFD` (`tokenizer.rs`), so it reports no
/// fault, though `csc` 4.8 drops the comment for them.
pub(super) fn decode(source: &str) -> Option<String> {
    let body = source.strip_prefix('&')?.strip_suffix(';')?;
    if let Some(numeric_body) = body.strip_prefix('#') {
        let (digits, radix) = match numeric_body.strip_prefix('x') {
            Some(hex_digits) => (hex_digits, 16),
            None => (numeric_body, 10),
        };
        // Validate digits first because `u32::from_str_radix` accepts a leading `+`, which XML forbids.
        if digits.is_empty() || !digits.chars().all(|ch| ch.is_digit(radix)) {
            return None;
        }
        return u32::from_str_radix(digits, radix).ok().and_then(char::from_u32).map(String::from);
    }
    match body {
        "amp" => Some("&".to_string()),
        "lt" => Some("<".to_string()),
        "gt" => Some(">".to_string()),
        "quot" => Some("\"".to_string()),
        "apos" => Some("'".to_string()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reference_decodes_by_one_of_the_five_names_or_its_number() {
        assert_eq!(decode("&amp;").as_deref(), Some("&"));
        assert_eq!(decode("&lt;").as_deref(), Some("<"));
        assert_eq!(decode("&gt;").as_deref(), Some(">"));
        assert_eq!(decode("&quot;").as_deref(), Some("\""));
        assert_eq!(decode("&apos;").as_deref(), Some("'"));
        assert_eq!(decode("&#65;").as_deref(), Some("A"));
        assert_eq!(decode("&#x41;").as_deref(), Some("A"));
        // The number of a reference is a code point of XML, and no C1 mapping of HTML changes it.
        assert_eq!(decode("&#x80;").as_deref(), Some("\u{80}"));
    }

    #[test]
    fn a_name_of_html_decodes_to_nothing() {
        for source in ["&nbsp;", "&copy;", "&AMP;", "&NotEqualTilde;", "&ampx;", "&nosuch;", "&;"] {
            assert_eq!(decode(source), None, "{source}");
        }
    }

    #[test]
    fn a_number_that_is_no_code_point_decodes_to_nothing() {
        for source in ["&#;", "&#x;", "&#xZ;", "&#X41;", "&#+65;", "&#x+41;", "&#1114112;", "&#xD800;"] {
            assert_eq!(decode(source), None, "{source}");
        }
    }
}
