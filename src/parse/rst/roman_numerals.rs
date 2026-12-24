// SPDX-License-Identifier: MIT
//! This module ports the roman numerals of `docutils/utils/_roman_numerals.py` (docutils 0.23.1).
//!
//! The parser of docutils reads a roman numeral to decide whether a line opens an enumerated list.
//! It writes the next numeral to see whether the next line continues the list.

/// These constants store the value of the smallest well-formed roman numeral, and of the largest.
const MIN: u32 = 1;
const MAX: u32 = 4999;

/// Returns the value of the roman numeral `string`, or `None` when it is not a well-formed numeral.
/// It ports `RomanNumeral.from_string`, which accepts one case only and no more than four `M`, three `C`, `X` or `I`
/// after the larger part.
pub(super) fn from_string(string: &str) -> Option<u32> {
    if string.is_empty() || !string.is_ascii() {
        return None;
    }
    let upper = if string.chars().all(|c| c.is_ascii_uppercase()) {
        string.to_string()
    } else if string.chars().all(|c| c.is_ascii_lowercase()) {
        string.to_ascii_uppercase()
    } else {
        return None;
    };
    let chars = upper.as_bytes();
    if !chars.iter().all(|c| b"IVXLCDM".contains(c)) {
        return None;
    }
    let bytes_at = |idx: usize, len: usize| chars.get(idx..(idx + len).min(chars.len())).unwrap_or(&[]);
    let mut result = 0;
    let mut idx = 0;
    for _ in 0..4 {
        if bytes_at(idx, 1) == b"M" {
            result += 1000;
            idx += 1;
        } else {
            break;
        }
    }
    if chars.len() == idx {
        return Some(result);
    }
    for (nine, four, five, one, tens) in [
        (b"CM".as_slice(), b"CD".as_slice(), b"D".as_slice(), b"C".as_slice(), [900, 400, 500, 100]),
        (b"XC".as_slice(), b"XL".as_slice(), b"L".as_slice(), b"X".as_slice(), [90, 40, 50, 10]),
        (b"IX".as_slice(), b"IV".as_slice(), b"V".as_slice(), b"I".as_slice(), [9, 4, 5, 1]),
    ] {
        if bytes_at(idx, 2) == nine {
            result += tens[0];
            idx += 2;
        } else if bytes_at(idx, 2) == four {
            result += tens[1];
            idx += 2;
        } else {
            if bytes_at(idx, 1) == five {
                result += tens[2];
                idx += 1;
            }
            for _ in 0..3 {
                if bytes_at(idx, 1) == one {
                    result += tens[3];
                    idx += 1;
                } else {
                    break;
                }
            }
        }
        if chars.len() == idx {
            return Some(result);
        }
    }
    None
}

/// Returns the numeral for `value` in uppercase, or `None` when `value` is out of range.
/// It ports `RomanNumeral.to_uppercase`, and the check of `RomanNumeral.__init__` that raises `OutOfRangeError`.
pub(super) fn to_uppercase(value: i128) -> Option<String> {
    if value < i128::from(MIN) || value > i128::from(MAX) {
        return None;
    }
    let mut n = value;
    let mut out = String::new();
    for (step, name) in [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ] {
        while n >= step {
            n -= step;
            out.push_str(name);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_well_formed_numeral_gives_its_value_in_one_case_only() {
        assert_eq!(from_string("iv"), Some(4));
        assert_eq!(from_string("XIV"), Some(14));
        assert_eq!(from_string("MCMXCIV"), Some(1994));
        assert_eq!(from_string("iiii"), None);
        assert_eq!(from_string("Iv"), None);
        assert_eq!(from_string("vx"), None);
    }

    #[test]
    fn a_value_in_range_gives_its_numeral() {
        assert_eq!(to_uppercase(1994).as_deref(), Some("MCMXCIV"));
        assert_eq!(to_uppercase(5000), None);
        assert_eq!(to_uppercase(0), None);
    }
}
