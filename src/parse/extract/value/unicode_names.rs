// SPDX-License-Identifier: MIT
//! This module finds the character that the Python escape `\N{name}` names.
//!
//! It follows `_getcode` and `_check_alias_and_seq` of `Modules/unicodedata.c` in `CPython` 3.15.2.
//! The parser of string literals calls them.
//! The name is not case sensitive, so `\N{bullet}` is `\N{BULLET}`.
//! Python computes the name of some characters from their code point.
//! They are the Hangul syllables and the ideographs whose name is a prefix and the code point, such as
//! `CJK UNIFIED IDEOGRAPH-4E00`.
//! The table has no entry for them.
//! An alias produces the character that it names, and a named sequence produces none, as `\N{name}` reads it.

mod table;

use std::sync::LazyLock;

use table::{DERIVED, NAMES, PREFIXES};

const S_BASE: u32 = 0xAC00;
const V_COUNT: usize = 21;
const T_COUNT: usize = 28;
const L_COUNT: usize = 19;

/// These are the names of the leading, the vowel and the trailing jamo that form a Hangul syllable.
/// `hangul_syllables` of `Modules/unicodedata.c` has the same names.
const LEADING: [&str; L_COUNT] =
    ["G", "GG", "N", "D", "DD", "R", "M", "B", "BB", "S", "SS", "", "J", "JJ", "C", "K", "T", "P", "H"];
const VOWEL: [&str; V_COUNT] = [
    "A", "AE", "YA", "YAE", "EO", "E", "YEO", "YE", "O", "WA", "WAE", "OE", "YO", "U", "WEO", "WE", "WI", "YU", "EU",
    "YI", "I",
];
const TRAILING: [&str; T_COUNT] = [
    "", "G", "GG", "GS", "N", "NJ", "NH", "D", "L", "LG", "LM", "LB", "LS", "LT", "LP", "LH", "M", "B", "BS", "S",
    "SS", "NG", "J", "C", "K", "T", "P", "H",
];

/// Returns the character that the escape `\N{name}` names, or `None` for a name that Python does not know.
pub(super) fn character(name: &str) -> Option<char> {
    let prefix = PREFIXES.iter().position(|prefix| starts_with_ignoring_case(name, prefix));
    let code = match prefix {
        Some(0) => hangul_syllable(&name[PREFIXES[0].len()..])?,
        Some(index) => {
            let code = hex_code(&name[PREFIXES[index].len()..])?;
            // A code point that Python assigns another prefix, or none, is not a name of it.
            (derived_prefix(code) == Some(index)).then_some(code)?
        }
        None => lookup(&name.to_ascii_uppercase())?,
    };
    char::from_u32(code)
}

/// Reports whether `name` starts with `prefix`, whatever the case of its ASCII letters.
fn starts_with_ignoring_case(name: &str, prefix: &str) -> bool {
    name.as_bytes().get(..prefix.len()).is_some_and(|head| head.eq_ignore_ascii_case(prefix.as_bytes()))
}

/// Returns the index of the prefix that forms the name of the code point `code`, or `None`.
fn derived_prefix(code: u32) -> Option<usize> {
    DERIVED.iter().find(|&&(first, last, _)| first <= code && code <= last).map(|&(_, _, index)| index)
}

/// Returns the number that the 4 to 6 hex digits `digits` represent, as `parse_hex_code` does.
/// The digits have no leading zero, and the number is no more than U+10FFFF.
fn hex_code(digits: &str) -> Option<u32> {
    if !(4..=6).contains(&digits.len()) || digits.starts_with('0') {
        return None;
    }
    if !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(digits, 16).ok().filter(|&code| code <= 0x10_FFFF)
}

/// Returns the code point of the Hangul syllable whose name is `HANGUL SYLLABLE ` and `jamo`.
/// Each jamo is the longest name of its column that the text starts with, as `find_syllable` finds it.
fn hangul_syllable(jamo: &str) -> Option<u32> {
    let longest = |text: &str, column: &[&str]| -> Option<(usize, usize)> {
        let mut found: Option<(usize, usize)> = None;
        for (index, name) in column.iter().enumerate() {
            if found.is_none_or(|(_, len)| name.len() > len) && starts_with_ignoring_case(text, name) {
                found = Some((index, name.len()));
            }
        }
        found
    };
    let (leading, first) = longest(jamo, &LEADING)?;
    let (vowel, second) = longest(jamo.get(first..)?, &VOWEL)?;
    let (trailing, third) = longest(jamo.get(first + second..)?, &TRAILING)?;
    if first + second + third != jamo.len() {
        return None;
    }
    let leading = u32::try_from(leading).ok()?;
    let vowel = u32::try_from(vowel).ok()?;
    let trailing = u32::try_from(trailing).ok()?;
    Some(S_BASE + (leading * u32::try_from(V_COUNT).ok()? + vowel) * u32::try_from(T_COUNT).ok()? + trailing)
}

/// These are the name and the code point of each line of the table, in the order of the bytes of the names.
/// Only an escape `\N{name}` needs them, so the first lookup builds them, in 1.5 ms and 842 KB in a release build.
/// A binary search that reads the lines of `NAMES` in place needs no copy, but it required 168 ms for 350,750 lookups.
/// The `Vec` required 42 ms for them.
/// A static array of the pairs required 47 ms, and it added 1.46 MB to the binary.
static ENTRIES: LazyLock<Vec<(&str, u32)>> = LazyLock::new(|| {
    NAMES
        .lines()
        .filter_map(|line| line.split_once(';'))
        .filter_map(|(name, code)| Some((name, u32::from_str_radix(code, 16).ok()?)))
        .collect()
});

/// Returns the code point of `name` in the table.
fn lookup(name: &str) -> Option<u32> {
    ENTRIES.binary_search_by(|(key, _)| key.cmp(&name)).ok().map(|at| ENTRIES[at].1)
}

#[cfg(test)]
mod tests;
