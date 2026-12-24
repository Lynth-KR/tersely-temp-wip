// SPDX-License-Identifier: MIT
use super::*;

#[test]
fn a_name_in_the_table_gives_its_character_whatever_its_case() {
    assert_eq!(character("BULLET"), Some('\u{2022}'));
    assert_eq!(character("bullet"), Some('\u{2022}'));
    assert_eq!(character("Latin Small Letter A"), Some('a'));
    assert_eq!(character("ABACUS"), Some('\u{1F9EE}'));
    assert_eq!(character("ZWSP"), Some('\u{200B}'));
}

#[test]
fn an_alias_gives_the_character_that_it_names() {
    assert_eq!(character("NBSP"), Some('\u{A0}'));
    assert_eq!(character("LATIN CAPITAL LETTER GHA"), Some('\u{1A2}'));
    assert_eq!(character("NULL"), Some('\0'));
    assert_eq!(character("LINE FEED"), Some('\n'));
}

#[test]
fn a_name_that_python_computes_gives_its_character() {
    assert_eq!(character("CJK UNIFIED IDEOGRAPH-4E00"), Some('\u{4E00}'));
    assert_eq!(character("cjk unified ideograph-4e00"), Some('\u{4E00}'));
    assert_eq!(character("CJK UNIFIED IDEOGRAPH-20000"), Some('\u{20000}'));
    assert_eq!(character("CJK COMPATIBILITY IDEOGRAPH-F900"), Some('\u{F900}'));
    assert_eq!(character("TANGUT IDEOGRAPH-17000"), Some('\u{17000}'));
    assert_eq!(character("KHITAN SMALL SCRIPT CHARACTER-18B00"), Some('\u{18B00}'));
    assert_eq!(character("NUSHU CHARACTER-1B170"), Some('\u{1B170}'));
    assert_eq!(character("EGYPTIAN HIEROGLYPH-13460"), Some('\u{13460}'));
    assert_eq!(character("HANGUL SYLLABLE GA"), Some('\u{AC00}'));
    assert_eq!(character("HANGUL SYLLABLE GAG"), Some('\u{AC01}'));
    assert_eq!(character("HANGUL SYLLABLE HIH"), Some('\u{D7A3}'));
    assert_eq!(character("HANGUL SYLLABLE A"), Some('\u{C544}'));
    assert_eq!(character("hangul syllable ssyaelb"), Some('\u{C357}'));
}

#[test]
fn a_computed_name_with_a_wrong_code_point_gives_nothing() {
    // The code point is not a character of the named kind, has a leading zero, has too few digits, or is not hex.
    // Each of the last three names contains no valid syllable.
    for name in [
        "CJK UNIFIED IDEOGRAPH-0041",
        "CJK UNIFIED IDEOGRAPH-04E00",
        "CJK UNIFIED IDEOGRAPH-4E0",
        "CJK UNIFIED IDEOGRAPH-4E0G",
        "CJK UNIFIED IDEOGRAPH-+E00",
        "CJK UNIFIED IDEOGRAPH-F900",
        "TANGUT IDEOGRAPH-4E00",
        "EGYPTIAN HIEROGLYPH-110000",
        "HANGUL SYLLABLE GAGX",
        "HANGUL SYLLABLE",
        "HANGUL SYLLABLE X",
    ] {
        assert_eq!(character(name), None, "{name}");
    }
}

#[test]
fn a_name_that_python_does_not_know_gives_nothing() {
    for name in ["", "NO SUCH NAME", "BULLET ", " BULLET", "BULLET;2022", "LATIN SMALL LETTER A WITH MACRON AND GRAVE"]
    {
        assert_eq!(character(name), None, "{name:?}");
    }
}

// These are the ranges of `derived_name_ranges` in `Modules/unicodename_db.h` of CPython 3.15.2.
// The table `DERIVED` joins the ranges that touch each other.
#[test]
fn the_ranges_of_computed_names_are_those_of_cpython() {
    let cpython: [(u32, u32, usize); 21] = [
        (0x3400, 0x4DBF, 1),
        (0x4E00, 0x9FFF, 1),
        (0xAC00, 0xD7A3, 0),
        (0xF900, 0xFA6D, 3),
        (0xFA70, 0xFAD9, 3),
        (0x13460, 0x143FA, 4),
        (0x17000, 0x187FF, 2),
        (0x18B00, 0x18CD5, 5),
        (0x18CFF, 0x18CFF, 5),
        (0x18D00, 0x18D1E, 2),
        (0x1B170, 0x1B2FB, 6),
        (0x20000, 0x2A6DF, 1),
        (0x2A700, 0x2B73F, 1),
        (0x2B740, 0x2B81D, 1),
        (0x2B820, 0x2CEAD, 1),
        (0x2CEB0, 0x2EBE0, 1),
        (0x2EBF0, 0x2EE5D, 1),
        (0x2F800, 0x2FA1D, 3),
        (0x30000, 0x3134A, 1),
        (0x31350, 0x323AF, 1),
        (0x323B0, 0x33479, 1),
    ];
    let mut joined: Vec<(u32, u32, usize)> = Vec::new();
    for (first, last, index) in cpython {
        match joined.last_mut() {
            Some(before) if before.2 == index && before.1 + 1 == first => before.1 = last,
            _ => joined.push((first, last, index)),
        }
    }
    assert_eq!(DERIVED, joined);
}

#[test]
fn the_table_is_in_the_order_of_the_bytes_and_each_line_has_a_name_and_a_code_point() {
    let mut before = "";
    for line in NAMES.lines() {
        let (name, code) = line.split_once(';').unwrap_or((line, ""));
        assert!(before < name, "{before} {name}");
        assert!(u32::from_str_radix(code, 16).is_ok(), "{line}");
        before = name;
    }
}
