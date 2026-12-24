// SPDX-License-Identifier: MIT
//! This module reads a line of a plain comment once and counts what the judgments of its shape need.
//!
//! One match determines the class of each character, as the table `InfoTable` of `CharInfo.h` in clang does.
//! The pass records as bits the columns that contain a character, so the projection of a table is a few bit operations.
//! The features of code are counts, ratios and flags, so their weights stay readable.

use std::ops::Range;

/// This constant is the number of words of 64 bits in a mask of columns.
/// A column past the last word counts as a character, so a gutter never forms there.
/// So the projection finds no table whose gutter starts past column 255.
/// No comment of 85 open-source projects contains such a table.
pub(super) const MASK_WORDS: usize = 4;

pub(super) const MASK_COLUMNS: usize = MASK_WORDS * 64;

/// This type is a set of columns, one bit for each column.
pub(super) type ColumnMask = [u64; MASK_WORDS];

const SPACE: u8 = 1;
const UPPER: u8 = 2;
const LOWER: u8 = 4;
const DIGIT: u8 = 8;
const UNDERSCORE: u8 = 16;
const OPERATOR: u8 = 32;
const BRACKET: u8 = 64;

/// Returns the class of `ch`, as bits.
fn char_class(ch: char) -> u8 {
    match ch {
        ' ' | '\t' => SPACE,
        'A'..='Z' => UPPER,
        'a'..='z' => LOWER,
        '0'..='9' => DIGIT,
        '_' => UNDERSCORE,
        '=' | '+' | '-' | '*' | '/' | '<' | '>' | '!' | '&' | '|' | '^' | '%' | '~' => OPERATOR,
        '(' | ')' | '[' | ']' | '{' | '}' => BRACKET,
        _ => 0,
    }
}

/// Returns `count` as a float, for a ratio of two counts.
pub(super) fn count_as_f64(count: usize) -> f64 {
    f64::from(u32::try_from(count).unwrap_or(u32::MAX))
}

/// Reports whether `word`, in lowercase, is a word that is frequent in English prose and rare in code.
fn is_prose_stop_word(word: &[u8]) -> bool {
    let mut lower = [0u8; 8];
    if word.len() > lower.len() {
        return false;
    }
    for (slot, byte) in lower.iter_mut().zip(word) {
        *slot = byte.to_ascii_lowercase();
    }
    matches!(
        &lower[..word.len()],
        b"a" | b"all"
            | b"also"
            | b"an"
            | b"and"
            | b"any"
            | b"are"
            | b"as"
            | b"at"
            | b"be"
            | b"been"
            | b"being"
            | b"but"
            | b"by"
            | b"can"
            | b"could"
            | b"do"
            | b"does"
            | b"each"
            | b"for"
            | b"from"
            | b"had"
            | b"has"
            | b"have"
            | b"he"
            | b"if"
            | b"in"
            | b"into"
            | b"is"
            | b"it"
            | b"its"
            | b"may"
            | b"more"
            | b"most"
            | b"must"
            | b"no"
            | b"not"
            | b"note"
            | b"of"
            | b"on"
            | b"only"
            | b"or"
            | b"other"
            | b"our"
            | b"see"
            | b"she"
            | b"should"
            | b"so"
            | b"some"
            | b"such"
            | b"than"
            | b"that"
            | b"the"
            | b"their"
            | b"then"
            | b"there"
            | b"these"
            | b"they"
            | b"this"
            | b"those"
            | b"to"
            | b"use"
            | b"used"
            | b"uses"
            | b"was"
            | b"we"
            | b"were"
            | b"when"
            | b"which"
            | b"who"
            | b"will"
            | b"with"
            | b"would"
            | b"you"
            | b"your"
    )
}

/// Reports whether `word` is a keyword or a common name of the languages that Tersely reads.
fn is_code_keyword(word: &[u8]) -> bool {
    matches!(
        word,
        b"assert"
            | b"async"
            | b"auto"
            | b"await"
            | b"bool"
            | b"boolean"
            | b"break"
            | b"case"
            | b"catch"
            | b"char"
            | b"class"
            | b"const"
            | b"continue"
            | b"def"
            | b"default"
            | b"define"
            | b"delete"
            | b"do"
            | b"double"
            | b"elif"
            | b"else"
            | b"end"
            | b"endif"
            | b"enum"
            | b"export"
            | b"extends"
            | b"extern"
            | b"false"
            | b"final"
            | b"finally"
            | b"float"
            | b"fn"
            | b"for"
            | b"from"
            | b"func"
            | b"function"
            | b"goto"
            | b"if"
            | b"ifdef"
            | b"ifndef"
            | b"impl"
            | b"implements"
            | b"import"
            | b"include"
            | b"inline"
            | b"int"
            | b"interface"
            | b"lambda"
            | b"let"
            | b"local"
            | b"long"
            | b"match"
            | b"module"
            | b"mut"
            | b"namespace"
            | b"new"
            | b"nil"
            | b"none"
            | b"null"
            | b"override"
            | b"package"
            | b"pragma"
            | b"private"
            | b"protected"
            | b"pub"
            | b"public"
            | b"require"
            | b"return"
            | b"self"
            | b"short"
            | b"signed"
            | b"sizeof"
            | b"static"
            | b"struct"
            | b"super"
            | b"switch"
            | b"template"
            | b"then"
            | b"this"
            | b"throw"
            | b"throws"
            | b"trait"
            | b"true"
            | b"try"
            | b"typedef"
            | b"typename"
            | b"undef"
            | b"union"
            | b"unsigned"
            | b"using"
            | b"val"
            | b"var"
            | b"virtual"
            | b"void"
            | b"while"
            | b"yield"
    )
}

/// These are the names of the features, in the order of `RowScan::features`.
pub(super) const FEATURES: [&str; 35] = [
    "ink",
    "letter_ratio",
    "digit_ratio",
    "op_ratio",
    "bracket_ratio",
    "nonascii",
    "stop_ratio",
    "stop_any",
    "word_run",
    "end_semi",
    "end_open",
    "end_close",
    "end_sentence",
    "end_colon",
    "only_brackets",
    "start_upper_word",
    "start_keyword",
    "start_hash_directive",
    "keyword_ratio",
    "call",
    "assign",
    "compare",
    "member",
    "snake_camel",
    "url",
    "html_only",
    "tag_start",
    "option_start",
    "hex",
    "backtick",
    "comment_mark",
    "sentence_start",
    "indent",
    "short",
    "digits_only",
];

/// This type contains the features of one line.
pub(super) type Features = [f64; FEATURES.len()];

/// This struct contains what `read_row` finds in a line of a plain comment.
pub(super) struct RowScan {
    /// These are the columns that contain a character.
    /// A tab outside a code span advances the column to the next multiple of 4, and a tab inside one fills one column.
    pub(super) ink: ColumnMask,
    /// This is the column after the last character.
    pub(super) width: usize,
    /// This is the column where the head of the line ends.
    /// The head is a list marker, or in a doc comment a tag with its name.
    /// The text of a head is not a cell to the left of a gutter.
    pub(super) head_end_column: usize,
    /// This is true when a run of 2 blanks or more appears inside the text.
    pub(super) has_inner_gap: bool,
    /// These are the columns that contain `.`, `!` or `?`, which can end a sentence before a gap of 2 blanks.
    pub(super) sentence_stops: ColumnMask,
    pub(super) features: Features,
}

fn set_column(mask: &mut ColumnMask, column: usize) {
    if column < MASK_COLUMNS {
        mask[column / 64] |= 1 << (column % 64);
    }
}

pub(super) fn column_range_mask(columns: Range<usize>) -> ColumnMask {
    let mut mask = [0u64; MASK_WORDS];
    for (word, bits) in mask.iter_mut().enumerate() {
        let low = (word * 64).max(columns.start);
        let high = ((word + 1) * 64).min(columns.end);
        if low < high {
            let width = high - low;
            let ones = if width == 64 { u64::MAX } else { (1u64 << width) - 1 };
            *bits = ones << (low - word * 64);
        }
    }
    mask
}

/// Returns the columns of `text` with each character at its column.
/// A tab advances the column to the next multiple of 4.
pub(super) fn expanded_columns(text: &str) -> Vec<char> {
    let mut chars = Vec::with_capacity(text.len());
    for ch in text.chars() {
        if ch == '\t' {
            chars.push(' ');
            while chars.len() % 4 != 0 {
                chars.push(' ');
            }
        } else {
            chars.push(ch);
        }
    }
    chars
}

/// Returns the column where the head of `columns` ends, or 0 without a head.
/// A head is a list marker, or in a doc comment `@tag` with an optional `[...]` and an optional following word.
fn head_end_column(columns: &[char], is_doc_comment: bool) -> usize {
    let start = columns.iter().position(|ch| *ch != ' ').unwrap_or(columns.len());
    let rest = &columns[start..];
    let has_space_at = |index: usize| rest.get(index).is_some_and(|ch| *ch == ' ');
    if is_doc_comment && rest.first() == Some(&'@') && rest.get(1).is_some_and(|ch| ch.is_alphanumeric() || *ch == '_')
    {
        let mut index = 1;
        while rest.get(index).is_some_and(|ch| ch.is_alphanumeric() || *ch == '_') {
            index += 1;
        }
        if rest.get(index) == Some(&'[') {
            while rest.get(index).is_some_and(|ch| *ch != ']') {
                index += 1;
            }
            index = (index + 1).min(rest.len());
        }
        let mut next = index;
        while has_space_at(next) {
            next += 1;
        }
        if next > index && next < rest.len() {
            index = next;
            while rest.get(index).is_some_and(|ch| *ch != ' ') {
                index += 1;
            }
        }
        return start + index;
    }
    let marker_len = match rest {
        ['-', '#', ..] => 2,
        ['-' | '*' | '+' | '\u{2022}' | 'o' | '.', ..] => 1,
        [ch, '.' | ')', ..] if ch.is_ascii_alphabetic() => 2,
        _ => {
            let digits = rest.iter().take_while(|ch| ch.is_ascii_digit()).count();
            if digits > 0 && matches!(rest.get(digits), Some('.' | ')')) { digits + 1 } else { 0 }
        }
    };
    if marker_len > 0 && has_space_at(marker_len) { start + marker_len } else { 0 }
}

/// Reports whether the text after the indent, `rest`, can open a head, so that `head_end_column` needs to read it.
fn can_open_head(rest: &[u8], is_doc_comment: bool) -> bool {
    match rest {
        [b'@', ..] => is_doc_comment,
        [b'-' | b'*' | b'+' | b'.' | b'o', ..] | [0xE2, 0x80, 0xA2, ..] => true,
        [byte, b'.' | b')', ..] => byte.is_ascii_alphanumeric(),
        [byte, ..] if byte.is_ascii_digit() => true,
        _ => false,
    }
}

/// Reads `text`, a line of a plain comment after its marker.
/// `is_doc_comment` indicates that the comment is a doc comment.
/// The doc tool of a doc comment reads the text after a tag head as prose.
pub(super) fn read_row(text: &str, is_doc_comment: bool) -> RowScan {
    let code_spans = code_span_ranges(text);
    let mut ink = [0u64; MASK_WORDS];
    let mut sentence_stops = [0u64; MASK_WORDS];
    let (mut column, mut width, mut indent_width, mut blank_run) = (0usize, 0usize, None, 0usize);
    let mut has_inner_gap = false;
    for (byte_offset, ch) in text.char_indices() {
        // A blank inside a code span is text that the author marked, and not a gap of a layout.
        let is_in_code_span = code_spans.iter().any(|span| span.contains(&byte_offset));
        if (ch == ' ' || ch == '\t') && !is_in_code_span {
            // The tab stop of 4 is a conventional constant and not a fitted one.
            // No labeled line of `tests/judge` contains a tab, so the fit cannot select a value.
            let next_column = if ch == '\t' { (column / 4 + 1) * 4 } else { column + 1 };
            blank_run += next_column - column;
            column = next_column;
            continue;
        }
        if indent_width.is_none() {
            indent_width = Some(column);
        } else if blank_run >= 2 {
            has_inner_gap = true;
        }
        blank_run = 0;
        set_column(&mut ink, column);
        if matches!(ch, '.' | '!' | '?') {
            set_column(&mut sentence_stops, column);
        }
        column += 1;
        width = column;
    }
    // A column past the masks counts as a character.
    if width > MASK_COLUMNS {
        ink[MASK_WORDS - 1] |= 1 << 63;
    }
    let indent_width = indent_width.unwrap_or(column);
    let head_end_column = if can_open_head(text.trim_start().as_bytes(), is_doc_comment) {
        head_end_column(&expanded_columns(text), is_doc_comment)
    } else {
        0
    };
    // For the features, code that the author marked as a code span is the word `code` in the sentence.
    // A row without a code span needs no copy of its text.
    let features = if code_spans.is_empty() {
        features_of(text.trim(), indent_width)
    } else {
        let mut normalized = String::with_capacity(text.len());
        let mut cursor = 0;
        for span in &code_spans {
            normalized.push_str(&text[cursor..span.start]);
            normalized.push_str("code");
            cursor = span.end;
        }
        normalized.push_str(&text[cursor..]);
        features_of(normalized.trim(), indent_width)
    };
    RowScan { ink, width, head_end_column, has_inner_gap, sentence_stops, features }
}

/// Returns the byte ranges of the code spans of `text`.
/// As in CommonMark 0.31.2, a run of backticks opens a span, and the next run of the same length closes it.
/// Unlike in CommonMark, a backtick after a backslash opens a span too.
fn code_span_ranges(text: &str) -> Vec<Range<usize>> {
    let bytes = text.as_bytes();
    let mut ranges = Vec::new();
    let backtick_run_len = |start: usize| bytes[start..].iter().take_while(|byte| **byte == b'`').count();
    let mut cursor = 0;
    while let Some(offset) = bytes[cursor..].iter().position(|byte| *byte == b'`') {
        let open_start = cursor + offset;
        let open_len = backtick_run_len(open_start);
        let mut search_start = open_start + open_len;
        let mut close_end = None;
        while let Some(next_offset) = bytes[search_start..].iter().position(|byte| *byte == b'`') {
            let run_start = search_start + next_offset;
            let run_len = backtick_run_len(run_start);
            if run_len == open_len {
                close_end = Some(run_start + run_len);
                break;
            }
            search_start = run_start + run_len;
        }
        match close_end {
            Some(end) => {
                ranges.push(open_start..end);
                cursor = end;
            }
            // A run that nothing closes is text.
            None => cursor = open_start + open_len,
        }
    }
    ranges
}

/// Returns the width of the indent of `text` in columns, with a tab to the next multiple of 4.
pub(super) fn indent_columns(text: &str) -> usize {
    let mut column = 0;
    for ch in text.chars() {
        match ch {
            ' ' => column += 1,
            '\t' => column = (column / 4 + 1) * 4,
            _ => break,
        }
    }
    column
}

/// Reports whether `text` contains a common word of English prose, or a word that starts with a letter past ASCII.
pub(super) fn has_common_word(text: &str) -> bool {
    text.split(|ch: char| !ch.is_alphanumeric() && ch != '_').any(|word| {
        is_prose_stop_word(word.as_bytes())
            || word.chars().next().is_some_and(|ch| !ch.is_ascii() && ch.is_alphabetic())
    })
}

/// Reports whether `byte` is a byte of a word, in the sense of `\w` in a regex.
/// A byte past ASCII belongs to a character that counts as a letter here.
fn is_word_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte >= 0x80
}

/// Counts the features of the trimmed text `text`, whose indent is `indent_width` columns.
#[expect(clippy::too_many_lines, reason = "one pass that counts each feature, in the order of FEATURES")]
fn features_of(text: &str, indent_width: usize) -> Features {
    let mut values = [0.0f64; FEATURES.len()];
    let bytes = text.as_bytes();
    let (Some(first_char), Some(last_char)) = (text.chars().next(), text.chars().next_back()) else {
        return values;
    };
    let (mut ink_count, mut letter_count, mut nonascii_count, mut digit_count, mut operator_count, mut bracket_count) =
        (0usize, 0usize, 0usize, 0usize, 0usize, 0usize);
    let (mut has_only_brackets, mut has_only_digits) = (true, true);
    let (mut word_count, mut stop_word_count, mut keyword_count, mut snake_camel_count) =
        (0usize, 0usize, 0usize, 0usize);
    let (mut starts_with_keyword, mut has_member_access, mut has_call, mut has_hex_run, mut has_comment_mark) =
        (false, false, false, false, false);
    let (mut has_comparison, mut has_double_equal, mut has_url, mut has_backtick, mut has_equal) =
        (false, false, false, false, false);
    let (mut lowercase_run, mut longest_lowercase_run, mut is_token_lowercase, mut is_in_token) =
        (0usize, 0usize, true, false);
    // These track the word as `[A-Za-z_][A-Za-z0-9_]*`, and the run of bytes of a word for the test of hex digits.
    let (mut word_start, mut hex_start) = (None::<usize>, None::<usize>);
    let mut byte_index = 0;
    while byte_index <= bytes.len() {
        let current_byte = bytes.get(byte_index).copied();
        if let Some(start) = word_start
            && !current_byte.is_some_and(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        {
            word_start = None;
            let word = &text[start..byte_index];
            word_count += 1;
            let is_keyword = is_code_keyword(word.as_bytes());
            starts_with_keyword |= start == 0 && is_keyword;
            stop_word_count += usize::from(is_prose_stop_word(word.as_bytes()));
            keyword_count += usize::from(is_keyword);
            snake_camel_count += usize::from(is_snake_or_camel(word.as_bytes()));
            let rest = &bytes[byte_index..];
            let starts_identifier_at =
                |skip: usize| rest.get(skip).is_some_and(|byte| byte.is_ascii_alphabetic() || *byte == b'_');
            has_member_access |= match rest {
                [b'.', ..] => starts_identifier_at(1),
                [b'-', b'>', ..] | [b':', b':', ..] => starts_identifier_at(2),
                _ => false,
            };
        }
        if let Some(start) = hex_start
            && !current_byte.is_some_and(is_word_byte)
        {
            hex_start = None;
            let token = &bytes[start..byte_index];
            let digits = token.strip_prefix(b"0x").filter(|rest| !rest.is_empty()).unwrap_or(token);
            // A shorter minimum judged more lines wrong in the cross-validation of `judge::fit`.
            // The fewest wrong judgments were 19,593 with 4 digits and 19,768 with any length, against 19,268 with 8.
            has_hex_run |= digits.len() >= 8 && digits.iter().all(u8::is_ascii_hexdigit);
        }
        if is_in_token && current_byte.is_none_or(|byte| byte == b' ') {
            is_in_token = false;
            if is_token_lowercase {
                lowercase_run += 1;
                longest_lowercase_run = longest_lowercase_run.max(lowercase_run);
            } else {
                lowercase_run = 0;
            }
        }
        let Some(byte) = current_byte else {
            break;
        };
        if byte != b' ' && !is_in_token {
            (is_in_token, is_token_lowercase) = (true, true);
        }
        if byte.is_ascii_alphabetic() || byte == b'_' {
            word_start = word_start.or(Some(byte_index));
        }
        if is_word_byte(byte) {
            hex_start = hex_start.or(Some(byte_index));
        }
        let previous_byte = byte_index.checked_sub(1).map(|index| bytes[index]);
        let next_byte = bytes.get(byte_index + 1).copied();
        if byte < 0x80 {
            let ch = char::from(byte);
            let char_kind = char_class(ch);
            ink_count += usize::from(char_kind & SPACE == 0);
            letter_count += usize::from(byte.is_ascii_alphabetic());
            digit_count += usize::from(byte.is_ascii_digit());
            operator_count += usize::from(char_kind & OPERATOR != 0);
            bracket_count += usize::from(char_kind & BRACKET != 0);
            has_only_brackets &= matches!(byte, b'{' | b'}' | b'(' | b')' | b'[' | b']' | b';' | b',' | b' ');
            has_only_digits &= byte.is_ascii_digit() || matches!(byte, b' ' | b',' | b'.' | b'-' | b'+' | b'x');
            is_token_lowercase &= byte == b' ' || byte.is_ascii_lowercase();
            match (byte, next_byte) {
                (b'(', _) => {
                    has_call |= previous_byte.is_some_and(|previous| {
                        previous.is_ascii_alphanumeric() || matches!(previous, b'_' | b']' | b'>' | b')')
                    });
                }
                (b'=', Some(b'=')) => (has_comparison, has_double_equal) = (true, true),
                (b'!' | b'<' | b'>', Some(b'=')) | (b'&', Some(b'&')) | (b'|', Some(b'|')) => has_comparison = true,
                (b':', Some(b'/')) => has_url |= bytes.get(byte_index + 2) == Some(&b'/'),
                (b'`', _) => has_backtick = true,
                _ => {}
            }
            has_equal |= byte == b'=';
            let follows_whitespace = previous_byte.is_none_or(|previous| previous.is_ascii_whitespace());
            has_comment_mark |= follows_whitespace
                && match (byte, next_byte, bytes.get(byte_index + 2).copied()) {
                    (b'/', Some(b'/' | b'*'), Some(following)) | (b'#', Some(following), _) => {
                        following.is_ascii_whitespace()
                    }
                    _ => false,
                };
        } else if byte >= 0xC0 {
            // This branch handles the first byte of a character past ASCII.
            let ch = text[byte_index..].chars().next().unwrap_or(' ');
            ink_count += 1;
            letter_count += usize::from(ch.is_alphabetic());
            nonascii_count += usize::from(ch.is_alphabetic());
            digit_count += usize::from(ch.is_numeric());
            (has_only_brackets, has_only_digits) = (false, false);
            is_token_lowercase &= ch.is_alphabetic() && ch.is_lowercase();
        }
        byte_index += 1;
    }
    let ink_count_f64 = count_as_f64(ink_count.max(1));
    let word_count_f64 = count_as_f64(word_count.max(1));
    let char_before_last = text.chars().rev().nth(1);
    let lowercase_tail_len = bytes[1..].iter().take_while(|byte| byte.is_ascii_lowercase()).count();
    // The cap of 80 characters reduces the wrong judgments in the cross-validation of `judge::fit` by 3%.
    values[0] = count_as_f64(ink_count.min(80)) / 80.0;
    values[1] = count_as_f64(letter_count) / ink_count_f64;
    values[2] = count_as_f64(digit_count) / ink_count_f64;
    values[3] = count_as_f64(operator_count) / ink_count_f64;
    values[4] = count_as_f64(bracket_count) / ink_count_f64;
    // A minimum of 1 produces the same fewest wrong judgments in the cross-validation of `judge::fit`.
    // It changed no judgment of a line with one letter past ASCII, in invented lines and in 85 open-source projects.
    values[5] = bool_feature(nonascii_count >= 2);
    values[6] = count_as_f64(stop_word_count) / word_count_f64;
    values[7] = bool_feature(stop_word_count > 0);
    // Without the cap of 8 words, the cross-validation of `judge::fit` has the same fewest wrong judgments.
    values[8] = count_as_f64(longest_lowercase_run.min(8)) / 8.0;
    values[9] = bool_feature(last_char == ';');
    values[10] = bool_feature(matches!(last_char, '{' | '(' | '[' | ','));
    values[11] = bool_feature(matches!(last_char, '}' | ')' | ']'));
    values[12] = bool_feature(
        matches!(last_char, '.' | '?' | '!')
            && char_before_last.is_some_and(|ch| ch.is_alphabetic() || matches!(ch, ')' | '"' | '\'' | '`')),
    );
    values[13] = bool_feature(last_char == ':');
    values[14] = bool_feature(has_only_brackets);
    values[15] = bool_feature(
        first_char.is_ascii_uppercase()
            && lowercase_tail_len > 0
            && bytes.get(1 + lowercase_tail_len).is_none_or(|byte| !is_word_byte(*byte)),
    );
    values[16] = bool_feature(starts_with_keyword);
    values[17] = bool_feature(first_char == '#' && is_preprocessor_directive(text));
    values[18] = count_as_f64(keyword_count) / word_count_f64;
    values[19] = bool_feature(has_call);
    values[20] = bool_feature(has_equal && !has_double_equal && has_assignment(bytes));
    values[21] = bool_feature(has_comparison);
    values[22] = bool_feature(has_member_access);
    // Without the cap of 4 names, the cross-validation of `judge::fit` has the same fewest wrong judgments.
    values[23] = count_as_f64(snake_camel_count.min(4)) / 4.0;
    values[24] = bool_feature(has_url);
    values[25] = bool_feature(first_char == '<' && is_html_only(bytes));
    values[26] = bool_feature(first_char == '@' && bytes.get(1).is_some_and(|byte| is_word_byte(*byte)));
    values[27] = bool_feature(match bytes {
        [b'-', b'-', byte, ..] | [b'-', byte, ..] => byte.is_ascii_alphabetic(),
        _ => false,
    });
    values[28] = bool_feature(has_hex_run);
    values[29] = bool_feature(has_backtick);
    values[30] = bool_feature(has_comment_mark);
    values[31] = bool_feature(first_char.is_uppercase() && longest_lowercase_run >= 2);
    values[32] = bool_feature(indent_width >= 2);
    values[33] = bool_feature(ink_count <= 3);
    values[34] = bool_feature(has_only_digits);
    values
}

/// Reports whether `word` is a name in snake case with an inner `_` and 3 bytes or more, or a name in camel case.
fn is_snake_or_camel(word: &[u8]) -> bool {
    let inner = word
        .iter()
        .position(|byte| *byte != b'_')
        .map_or(0..0, |start| start..word.iter().rposition(|byte| *byte != b'_').map_or(start, |end| end + 1));
    word.len() > 2 && word[inner].contains(&b'_')
        || word.windows(2).any(|pair| pair[0].is_ascii_lowercase() && pair[1].is_ascii_uppercase())
}

fn bool_feature(value: bool) -> f64 {
    if value { 1.0 } else { 0.0 }
}

/// Reports whether `text` starts with a directive of the C preprocessor, such as `#include` or `#define`.
/// The names are those of C23.
fn is_preprocessor_directive(text: &str) -> bool {
    let Some(rest) = text.strip_prefix('#') else {
        return false;
    };
    let directive = rest.trim_start();
    let name_len = directive.bytes().take_while(|&byte| is_word_byte(byte)).count();
    match &directive[..name_len] {
        "if" | "ifdef" | "ifndef" | "elif" | "elifdef" | "elifndef" | "else" | "endif" | "include" | "embed"
        | "define" | "undef" | "pragma" => true,
        // A comment inside commented-out Python can start with one of these words, such as `# warning message`.
        "error" | "line" | "warning" => directive.len() == rest.len(),
        _ => false,
    }
}

/// Reports an assignment, which is a name, `)` or `]`, then `=`, `+=` and the like or `:=`, then no second `=`.
fn has_assignment(bytes: &[u8]) -> bool {
    for (index, &byte) in bytes.iter().enumerate() {
        if byte != b'=' || bytes.get(index + 1) == Some(&b'=') {
            continue;
        }
        let mut before = index;
        if before > 0 && matches!(bytes[before - 1], b'-' | b'+' | b'*' | b'/' | b'%' | b'|' | b'&' | b'^' | b':') {
            before -= 1;
        }
        while before > 0 && bytes[before - 1] == b' ' {
            before -= 1;
        }
        if before == 0
            || !(bytes[before - 1].is_ascii_alphanumeric() || matches!(bytes[before - 1], b'_' | b']' | b')'))
        {
            continue;
        }
        let mut after = index + 1;
        while bytes.get(after) == Some(&b' ') {
            after += 1;
        }
        if bytes.get(after).is_some_and(|next_byte| *next_byte != b'=') {
            return true;
        }
    }
    false
}

/// Reports whether `bytes` contains only HTML tags, such as `<p>` or `</ul>`.
fn is_html_only(bytes: &[u8]) -> bool {
    let mut index = 0;
    let mut tag_count = 0;
    loop {
        while bytes.get(index).is_some_and(u8::is_ascii_whitespace) {
            index += 1;
        }
        if index == bytes.len() {
            return tag_count > 0;
        }
        if bytes[index] != b'<' {
            return false;
        }
        let name_start = if bytes.get(index + 1) == Some(&b'/') { index + 2 } else { index + 1 };
        if !bytes.get(name_start).is_some_and(u8::is_ascii_alphabetic) {
            return false;
        }
        let Some(close_offset) = bytes[name_start..].iter().position(|byte| *byte == b'>') else {
            return false;
        };
        index = name_start + close_offset + 1;
        tag_count += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_directive_of_the_preprocessor_has_a_name_of_c23() {
        for text in [
            "#include <a.h>",
            "# define X",
            "#elif X",
            "# elifdef X",
            "#error \"X\"",
            "#line 12",
            "#warning X",
            "#endif",
        ] {
            assert!(is_preprocessor_directive(text), "{text}");
        }
        for text in ["#includes", "# error message", "# line of text", "# warning message", "#region", "#", "error"] {
            assert!(!is_preprocessor_directive(text), "{text}");
        }
    }
}
