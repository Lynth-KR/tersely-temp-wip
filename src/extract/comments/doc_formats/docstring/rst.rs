// SPDX-License-Identifier: MIT AND BSD-2-Clause
//! This module ports the body parser of docutils 0.23.1 for the decisions that Tersely needs.
//! The port follows the states `Body`, `Text` and `Line` of `parsers/rst/states.py`.
//! It follows the blocks of lines of `statemachine.py` too.
//! It builds no nodes.
//! It reads the lines as docutils does, and gives each row the role of the node that docutils makes of it.
//! A paragraph stays undecided, and the caller reads an undecided row as prose.
//! Docutils reads a list with a state machine of its own, such as `BulletList` or `FieldList`.
//! Such a machine hands every line that is no item of its list back to `Body`.
//! So the loop of `Parser::body` reads each item as the state `Body` does.

use std::sync::LazyLock;

use fancy_regex::Regex as FancyRegex;
use regex::Regex;

use super::directives::{Argument, Body, Content, Options, Spec, spec_of};
use super::line::{Line, indent_chars, is_space};
use crate::extract::comments::doc_formats::inline::Edit;
use crate::extract::comments::doc_formats::{Role, Row};

const SIMPLENAME: &str = r"(?:[^\W_])+(?:[-._+:](?:[^\W_])+)*";

/// This pattern is `Body.patterns['bullet']`.
static BULLET_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::extract::compile_regex(r"\A[-+*\u{2022}\u{2023}\u{2043}](?: +|\z)"));

const ENUM: &str = r"(?:[0-9]+|[a-z]|[A-Z]|[ivxlcdm]+|[IVXLCDM]+|#)";

/// This pattern is `Body.patterns['enumerator']`.
static ENUMERATOR_RE: LazyLock<Regex> = LazyLock::new(|| {
    crate::extract::compile_regex(&format!(
        r"\A(?:(?P<parens>\((?P<p>{ENUM})\))|(?P<rparen>(?P<r>{ENUM})\))|(?P<period>(?P<d>{ENUM})\.))(?: +|\z)"
    ))
});

/// This pattern is `Body.patterns['field_marker']`.
static FIELD_RE: LazyLock<FancyRegex> =
    LazyLock::new(|| crate::extract::compile_fancy_regex(r"\A:(?![: ])(?:[^:\\]|\\.|:(?![ `]|\z))*(?<! ):(?: +|\z)"));

/// This pattern is `Body.patterns['option_marker']`, built from the fragments of `Body.pats`.
static OPTION_RE: LazyLock<Regex> = LazyLock::new(|| {
    let optarg = r"(?:[a-zA-Z][a-zA-Z0-9_-]*|<[^<>]+>)";
    let shortopt = format!(r"(?:-|\+)[a-zA-Z0-9](?: ?{optarg})?");
    let longopt = format!(r"(?:--|/)[a-zA-Z0-9][a-zA-Z0-9_-]*(?:[ =]{optarg})?");
    let option = format!("(?:{shortopt}|{longopt})");
    crate::extract::compile_regex(&format!(r"\A{option}(?:, {option})*(?:  +| ?\z)"))
});

/// This pattern is `Body.patterns['doctest']`.
static DOCTEST_RE: LazyLock<Regex> = LazyLock::new(|| crate::extract::compile_regex(r"\A>>>(?: +|\z)"));

/// This pattern is `Body.patterns['line_block']`.
static LINE_BLOCK_RE: LazyLock<Regex> = LazyLock::new(|| crate::extract::compile_regex(r"\A\|(?: +|\z)"));

/// This pattern is `Body.grid_table_top_pat`.
static GRID_TOP_RE: LazyLock<Regex> = LazyLock::new(|| crate::extract::compile_regex(r"\A\+-[-+]+-\+ *\z"));

/// This pattern is `Body.simple_table_top_pat`.
static SIMPLE_TOP_RE: LazyLock<Regex> = LazyLock::new(|| crate::extract::compile_regex(r"\A=+(?: +=+)+ *\z"));

/// This pattern is `Body.simple_table_border_pat`.
static SIMPLE_BORDER_RE: LazyLock<Regex> = LazyLock::new(|| crate::extract::compile_regex(r"\A=+[ =]*\z"));

/// This pattern is `Body.patterns['explicit_markup']`.
static EXPLICIT_RE: LazyLock<Regex> = LazyLock::new(|| crate::extract::compile_regex(r"\A\.\.(?: +|\z)"));

/// This pattern is `Body.patterns['anonymous']`.
static ANONYMOUS_RE: LazyLock<Regex> = LazyLock::new(|| crate::extract::compile_regex(r"\A__(?: +|\z)"));

/// This pattern is the footnote pattern of `Body.explicit.constructs`.
static FOOTNOTE_RE: LazyLock<Regex> = LazyLock::new(|| {
    crate::extract::compile_regex(&format!(r"\A\.\.[ ]+\[(?:[0-9]+|\#|\#{SIMPLENAME}|\*)\](?: +|\z)"))
});

/// This pattern is the citation pattern of `Body.explicit.constructs`.
static CITATION_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::extract::compile_regex(&format!(r"\A\.\.[ ]+\[{SIMPLENAME}\](?: +|\z)")));

/// This pattern is the start of the hyperlink target pattern of `Body.explicit.constructs`.
/// The caller tests its look-ahead.
static TARGET_RE: LazyLock<Regex> = LazyLock::new(|| crate::extract::compile_regex(r"\A\.\.[ ]+_"));

/// This pattern is the start of the substitution pattern of `Body.explicit.constructs`.
/// The caller tests its look-ahead.
static SUBSTITUTION_RE: LazyLock<Regex> = LazyLock::new(|| crate::extract::compile_regex(r"\A\.\.[ ]+\|"));

/// This pattern is the directive pattern of `Body.explicit.constructs`.
static DIRECTIVE_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::extract::compile_regex(&format!(r"\A\.\.[ ]+({SIMPLENAME})[ ]?::(?: +|\z)")));

/// This pattern is `SubstitutionDef.patterns['embedded_directive']`.
static EMBEDDED_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::extract::compile_regex(&format!(r"\A({SIMPLENAME})::(?: +|\z)")));

/// This pattern is `Body.explicit.patterns.target`, and it matches the text after `.. _`.
static TARGET_NAME_RE: LazyLock<FancyRegex> = LazyLock::new(|| {
    crate::extract::compile_fancy_regex(
        r"\A(?:_|(?!_)(?P<quote>`?)(?![ `])(?P<name>.+?)(?<![ \n\\])(?P=quote))(?<!(?<!\\):)(?<![ \n\\]) ?:(?: +|\z)",
    )
});

/// This pattern matches the first word of the argument of `VersionChange` in `sphinx/domains/changeset.py`.
static VERSION_RE: LazyLock<Regex> = LazyLock::new(|| crate::extract::compile_regex(r"\A\S+\s*"));

static ROMAN_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::extract::compile_regex(r"\A(M{0,4})(CM|CD|D?C{0,3})(XC|XL|L?X{0,3})(IX|IV|V?I{0,3})\z"));

/// This parser reads lines and decides the rows that hold them.
pub(super) struct Parser<'a, F> {
    rows: &'a mut [Row],
    is_tag: F,
    depth: usize,
}

/// This limit stops the nesting of blocks, such as quotes in quotes.
/// Python stops docutils at its recursion limit, and a block deeper than this limit stays prose.
const MAX_DEPTH: usize = 100;

/// Parses `lines` as the content of a docstring.
/// It can hold titles, and the Python domain reads its field lists.
/// `is_tag` tells whether the text of a line is a tag of the project, and such a line is no term of a definition list.
pub(super) fn read<F: FnMut(&str) -> bool>(rows: &mut [Row], lines: &[Line], is_tag: F) {
    let mut parser = Parser { rows, is_tag, depth: 0 };
    parser.body(lines, true, true);
}

/// Returns the indented block that starts at `start`, and the line where it ends, as `StringList.get_indented` does.
/// `first_indent` is the byte where the first line starts.
/// `block_indent` is the indent of the other lines in characters.
/// A caller that knows no indent passes `None`, and the common indent of the lines goes.
fn get_indented(
    lines: &[Line],
    start: usize,
    until_blank: bool,
    block_indent: Option<usize>,
    first_indent: Option<usize>,
) -> (Vec<Line>, usize) {
    let mut indent = block_indent;
    let mut end = start;
    if first_indent.is_some() {
        end += 1;
    }
    while end < lines.len() {
        let line = &lines[end];
        // `StringList.get_indented` in `statemachine.py`.
        if !line.text.is_empty()
            && (!line.text.starts_with(' ') || block_indent.is_some_and(|width| !is_blank_start(&line.text, width)))
        {
            break;
        }
        let stripped = line.text.trim_start_matches(is_space);
        if stripped.is_empty() {
            if until_blank {
                break;
            }
        } else if block_indent.is_none() {
            let width = indent_chars(&line.text);
            indent = Some(indent.map_or(width, |known| known.min(width)));
        }
        end += 1;
    }
    let mut block: Vec<Line> = lines[start..end.min(lines.len())].to_vec();
    if let (Some(first), Some(head)) = (first_indent, block.first_mut()) {
        *head = head.skip(first);
    }
    if let Some(width) = indent.filter(|&width| width > 0) {
        let skip = usize::from(first_indent.is_some());
        for line in block.iter_mut().skip(skip) {
            *line = line.skip_chars(width);
        }
    }
    (block, end)
}

/// Reports whether the first `width` characters of `text` are whitespace, as `line[:block_indent].strip()` tests it.
fn is_blank_start(text: &str, width: usize) -> bool {
    text.chars().take(width).all(is_space)
}

/// Removes the blank lines at the start, as `StringList.trim_start` does in a loop.
fn trim_blank_start(block: &mut Vec<Line>) {
    let lead = block.iter().take_while(|line| line.blank()).count();
    block.drain(..lead);
}

fn trim_blank_end(block: &mut Vec<Line>) {
    while block.last().is_some_and(Line::blank) {
        block.pop();
    }
}

/// Returns the name between the first colon of `marker` and its last colon, as `Body.parse_field_marker` does.
fn field_name(marker: &str) -> &str {
    marker.rfind(':').map_or("", |last| marker.get(1..last).unwrap_or("")).trim()
}

/// Returns the width of `text` in columns, where a wide East Asian character counts twice.
/// This follows `column_width` in `utils/__init__.py`, but it does not know the combining characters.
fn column_width(text: &str) -> usize {
    text.chars()
        .map(|ch| match u32::from(ch) {
            0x1100..=0x115F
            | 0x2E80..=0x303E
            | 0x3041..=0x33FF
            | 0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xA000..=0xA4CF
            | 0xAC00..=0xD7A3
            | 0xF900..=0xFAFF
            | 0xFE30..=0xFE4F
            | 0xFF00..=0xFF60
            | 0xFFE0..=0xFFE6
            | 0x2_0000..=0x3_FFFD => 2,
            _ => 1,
        })
        .sum()
}

/// Reports whether `text` is one punctuation character, repeated, and spaces after it (`Body.patterns['line']`).
fn is_adornment(text: &str) -> bool {
    let text = text.trim_end();
    let mut chars = text.chars();
    chars.next().is_some_and(|first| first.is_ascii_punctuation() && chars.all(|ch| ch == first))
}

/// Returns the value of the Roman numeral `text`, as `RomanNumeral.from_string` of docutils reads it.
fn roman_value(text: &str) -> Option<u32> {
    let upper = if text.chars().all(|ch| ch.is_ascii_uppercase()) {
        text.to_string()
    } else if text.chars().all(|ch| ch.is_ascii_lowercase()) {
        text.to_ascii_uppercase()
    } else {
        return None;
    };
    let caps = ROMAN_RE.captures(&upper)?;
    let mut total = 0u32;
    for (group, value) in [(1, 1000u32), (2, 100), (3, 10), (4, 1)] {
        let part = caps.get(group)?.as_str();
        total += match (part.len(), part) {
            (0, _) => 0,
            (_, "CM" | "XC" | "IX") => 9 * value,
            (_, "CD" | "XL" | "IV") => 4 * value,
            _ => {
                let fives = u32::from(part.starts_with(['D', 'L', 'V']));
                let ones =
                    u32::try_from(part.chars().filter(|&ch| ch == 'M' || ch == 'C' || ch == 'X' || ch == 'I').count())
                        .ok()?;
                (fives * 5 + ones) * value
            }
        };
    }
    (total > 0).then_some(total)
}

/// Returns the sequence and the ordinal of the enumerator `text`, as `Body.parse_enumerator` does.
/// The ordinal is `None` for an invalid Roman numeral.
fn parse_enumerator(text: &str) -> (&'static str, Option<u32>) {
    let sequence = if text == "#" {
        "#"
    } else if text == "i" {
        "lowerroman"
    } else if text == "I" {
        "upperroman"
    } else if text.chars().all(|ch| ch.is_ascii_digit()) {
        "arabic"
    } else if text.len() == 1 && text.chars().all(|ch| ch.is_ascii_lowercase()) {
        "loweralpha"
    } else if text.len() == 1 && text.chars().all(|ch| ch.is_ascii_uppercase()) {
        "upperalpha"
    } else if text.chars().all(|ch| "ivxlcdm".contains(ch)) {
        "lowerroman"
    } else {
        "upperroman"
    };
    let ordinal = match sequence {
        "#" => Some(1),
        "arabic" => text.parse().ok(),
        "loweralpha" => text.bytes().next().map(|byte| u32::from(byte) - u32::from(b'a') + 1),
        "upperalpha" => text.bytes().next().map(|byte| u32::from(byte) - u32::from(b'A') + 1),
        _ => roman_value(text),
    };
    (sequence, ordinal)
}

/// Returns the text that the next enumerator of the list starts with, as `Body.make_enumerator` does.
fn next_enumerators(ordinal: u32, sequence: &str, prefix: &str, suffix: &str) -> Option<(String, String)> {
    let enumerator = match sequence {
        "#" => "#".to_string(),
        "arabic" => ordinal.to_string(),
        "loweralpha" | "upperalpha" => {
            let letter = char::from_u32(u32::from(b'a') + ordinal.checked_sub(1)?).filter(char::is_ascii_lowercase)?;
            if sequence == "upperalpha" { letter.to_ascii_uppercase().to_string() } else { letter.to_string() }
        }
        _ => {
            let roman = to_roman(ordinal)?;
            if sequence == "lowerroman" { roman.to_ascii_lowercase() } else { roman }
        }
    };
    Some((format!("{prefix}{enumerator}{suffix} "), format!("{prefix}#{suffix} ")))
}

fn to_roman(mut ordinal: u32) -> Option<String> {
    if !(1..=4999).contains(&ordinal) {
        return None;
    }
    let mut out = String::new();
    for (value, text) in [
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
        while ordinal >= value {
            out.push_str(text);
            ordinal -= value;
        }
    }
    Some(out)
}

/// Returns where the attribution marker of `text` ends, as `Body.attribution_pattern` matches it.
fn attribution_end(text: &str) -> Option<usize> {
    let dashes = text.bytes().take_while(|&byte| byte == b'-').count();
    let marker = if dashes == 2 || dashes == 3 {
        dashes
    } else if text.starts_with('\u{2014}') {
        '\u{2014}'.len_utf8()
    } else {
        return None;
    };
    let rest = &text[marker..];
    let spaces = rest.len() - rest.trim_start_matches(' ').len();
    (rest.len() > spaces).then_some(marker + spaces)
}

impl<F: FnMut(&str) -> bool> Parser<'_, F> {
    /// Decides the row of `line` as markup, unless an earlier rule decided it.
    fn markup(&mut self, line: &Line) {
        if !line.blank()
            && let Some(row) = line.row.and_then(|at| self.rows.get_mut(at))
            && row.role.is_none()
        {
            row.markup();
        }
    }

    fn markup_all(&mut self, lines: &[Line]) {
        for line in lines {
            self.markup(line);
        }
    }

    fn code(&mut self, line: &Line) {
        if !line.blank()
            && let Some(row) = line.row.and_then(|at| self.rows.get_mut(at))
            && row.role.is_none()
        {
            row.untagged(Role::Code);
        }
    }

    /// Starts the prose of the row of `line` at byte `from` of `line`, unless an earlier rule decided the row.
    /// The row is markup when no text follows `from`.
    fn head(&mut self, line: &Line, from: usize, tagged: bool) {
        if line.text.get(from..).is_none_or(|rest| rest.trim().is_empty()) {
            self.markup(line);
        } else if let Some(row) = line.row.and_then(|at| self.rows.get_mut(at))
            && row.role.is_none()
        {
            row.prose_from(line.place(from), tagged);
        }
    }

    /// Rewrites the row of `line` as a Markdown heading, as `# Title`, and keeps the places of its columns.
    /// The title is the text of `line` from byte `from`.
    /// Napoleon generates the label of a rubric that it makes of a section header.
    /// Then the title is the text of the row.
    /// A section header of napoleon that ends with a colon loses it, as the label of the rubric has none.
    /// The tool renders a title as text, and the reader of Markdown reads the heading as a heading, not as a sentence.
    fn heading(&mut self, line: &Line, from: usize) {
        let Some(row) = line.row.and_then(|at| self.rows.get_mut(at)) else {
            return;
        };
        if row.role.is_some() {
            return;
        }
        let generated = from >= line.text.len() || from < line.synth;
        let begin = if generated { 0 } else { line.place(from) };
        let trimmed = row.text.trim_end();
        let trimmed = if generated { trimmed.trim_end_matches(':').trim_end() } else { trimmed };
        let start = begin + (row.text[begin..].len() - row.text[begin..].trim_start().len());
        if start >= trimmed.len() {
            row.markup();
            return;
        }
        let mut edit = Edit::new(&row.text, &row.columns);
        edit.put("# ", None);
        edit.drop(start);
        edit.keep(trimmed.len());
        edit.drop(row.text.len());
        if let Some((text, columns)) = edit.done() {
            row.text = text;
            row.columns = columns;
        }
        row.prose_from(0, false);
    }

    /// Makes the row of `line` start a segment, as the first line of a body does.
    fn begin(&mut self, line: &Line, tagged: bool) {
        if let Some(row) = line.row.and_then(|at| self.rows.get_mut(at))
            && matches!(row.role, None | Some(Role::Prose))
        {
            if tagged {
                row.begin_tagged();
            } else {
                row.begin = true;
            }
        }
    }

    /// Reads the lines as the `Body` state machine does, up to their end.
    /// `titles` is `match_titles` of the state machine.
    /// `top` tells that the lines are the content of the docstring.
    fn body(&mut self, lines: &[Line], titles: bool, mut top: bool) {
        if self.depth >= MAX_DEPTH {
            return;
        }
        self.depth += 1;
        let mut at = 0;
        while at < lines.len() {
            at = self.transition(lines, at, titles, &mut top);
        }
        self.depth -= 1;
    }

    /// Reads the content of a construct, as `RSTState.nested_parse` does with the `Body` state.
    fn nested(&mut self, lines: &[Line]) {
        self.body(lines, false, false);
    }

    /// Reads the construct that starts at line `at`, and returns the line where the next construct starts.
    /// This follows `check_line` of the state machine with the transitions of `Body.initial_transitions`.
    fn transition(&mut self, lines: &[Line], at: usize, titles: bool, top: &mut bool) -> usize {
        let line = &lines[at];
        let text = line.text.as_str();
        if line.blank() {
            return at + 1;
        }
        // The transition `StateWS.indent` comes before the transitions of `Body`.
        if text.starts_with(' ') {
            return self.indent(lines, at);
        }
        if let Some(found) = BULLET_RE.find(text) {
            return self.list_item(lines, at, found.end());
        }
        if let Some(caps) = ENUMERATOR_RE.captures(text) {
            let end = caps.get(0).map_or(0, |whole| whole.end());
            if Self::is_enumerated_list_item(lines, at, &caps) {
                return self.list_item(lines, at, end);
            }
            // The line has no description, so `TransitionCorrection('text')` reads it as text.
            return self.text(lines, at, titles, top);
        }
        if let Ok(Some(found)) = FIELD_RE.find(text) {
            return self.field(lines, at, found.end(), *top);
        }
        if let Some(found) = OPTION_RE.find(text) {
            return self.option_item(lines, at, found.end(), titles, top);
        }
        if DOCTEST_RE.is_match(text) {
            let mut end = at;
            while end < lines.len() && !lines[end].blank() {
                self.code(&lines[end]);
                end += 1;
            }
            return end;
        }
        if let Some(found) = LINE_BLOCK_RE.find(text) {
            let (_, end) = get_indented(lines, at, true, None, Some(found.end()));
            self.head(line, found.end(), false);
            return end;
        }
        if GRID_TOP_RE.is_match(text) {
            return self.grid_table(lines, at, titles, top);
        }
        if SIMPLE_TOP_RE.is_match(text) {
            return self.simple_table(lines, at);
        }
        if EXPLICIT_RE.is_match(text) {
            return self.explicit_markup(lines, at);
        }
        if let Some(found) = ANONYMOUS_RE.find(text) {
            let (block, end) = get_indented(lines, at, true, None, Some(found.end()));
            self.markup(line);
            self.markup_all(&block);
            return end;
        }
        if is_adornment(text) {
            return self.adornment(lines, at, titles, top);
        }
        self.text(lines, at, titles, top)
    }

    /// Reads a block quote, as `Body.indent` does.
    fn indent(&mut self, lines: &[Line], at: usize) -> usize {
        let (mut block, end) = get_indented(lines, at, false, None, None);
        trim_blank_start(&mut block);
        self.block_quote(block);
        end
    }

    /// Reads the quotes of a block, and splits the attribution off each one, as `Body.block_quote` does.
    fn block_quote(&mut self, mut indented: Vec<Line>) {
        while !indented.is_empty() {
            let Some((content_end, attribution_end, marker_end)) = Self::split_attribution(&indented) else {
                self.nested(&indented);
                return;
            };
            let content = indented[..content_end].to_vec();
            self.nested(&content);
            self.head(&indented[content_end], marker_end, false);
            indented = indented[attribution_end..].to_vec();
            trim_blank_start(&mut indented);
        }
    }

    /// Returns where an attribution starts, where it ends and where its marker ends, as `Body.split_attribution` does.
    fn split_attribution(indented: &[Line]) -> Option<(usize, usize, usize)> {
        let mut blank = None;
        let mut nonblank_seen = false;
        for (at, line) in indented.iter().enumerate() {
            let text = line.text.trim_end();
            if text.is_empty() {
                blank = Some(at);
                continue;
            }
            if nonblank_seen
                && at > 0
                && blank == Some(at - 1)
                && let Some(marker_end) = attribution_end(text)
                && let Some(end) = Self::check_attribution(indented, at)
            {
                return Some((at, end, marker_end));
            }
            nonblank_seen = true;
        }
        None
    }

    /// Returns the line after the attribution, or `None` when its shape is wrong, as `Body.check_attribution` does.
    fn check_attribution(indented: &[Line], start: usize) -> Option<usize> {
        let mut indent: Option<usize> = None;
        let mut at = start + 1;
        while at < indented.len() {
            let text = indented[at].text.trim_end();
            if text.is_empty() {
                break;
            }
            let width = text.len() - text.trim_start().len();
            match indent {
                None => indent = Some(width),
                Some(known) if known != width => return None,
                Some(_) => {}
            }
            at += 1;
        }
        Some(at)
    }

    /// Reads a list item with its text and its indented lines.
    /// This follows `Body.bullet`, `Body.enumerator` and `Body.list_item`.
    fn list_item(&mut self, lines: &[Line], at: usize, end: usize) -> usize {
        let line = &lines[at];
        let block_indent = line.text[..end].chars().count();
        let (mut block, next) = if line.text.len() > end {
            get_indented(lines, at, false, Some(block_indent), Some(end))
        } else {
            get_indented(lines, at, false, None, Some(end))
        };
        trim_blank_start(&mut block);
        self.nested(&block);
        next
    }

    /// Reports whether the ordinal is valid and the next line is blank, indented or the next enumerator.
    /// This follows `Body.is_enumerated_list_item`.
    fn is_enumerated_list_item(lines: &[Line], at: usize, caps: &regex::Captures<'_>) -> bool {
        let (text, prefix, suffix) = if let Some(found) = caps.name("p") {
            (found.as_str(), "(", ")")
        } else if let Some(found) = caps.name("r") {
            (found.as_str(), "", ")")
        } else {
            (caps.name("d").map_or("", |found| found.as_str()), "", ".")
        };
        let (sequence, ordinal) = parse_enumerator(text);
        let Some(ordinal) = ordinal else {
            return false;
        };
        let Some(next) = lines.get(at + 1) else {
            return true;
        };
        if next.text.chars().next().is_none_or(char::is_whitespace) {
            return true;
        }
        next_enumerators(ordinal + 1, sequence, prefix, suffix)
            .is_some_and(|(plain, auto)| next.text.starts_with(&plain) || next.text.starts_with(&auto))
    }

    /// Reads a field of a field list, as `Body.field` does.
    /// The Python domain of Sphinx turns the field lists of the docstring into entries (`sphinx/util/docfields.py`).
    /// It makes cross references of the types.
    /// `filter_meta_fields` in `sphinx/domains/python/__init__.py` removes `meta`.
    fn field(&mut self, lines: &[Line], at: usize, end: usize, top: bool) -> usize {
        let line = &lines[at];
        let (mut block, next) = get_indented(lines, at, false, None, Some(end));
        let name = field_name(&line.text[..end]);
        let kind = name.split_whitespace().next().unwrap_or("");
        if top
            && (matches!(kind, "type" | "paramtype" | "vartype" | "rtype")
                || name == "meta"
                || name.starts_with("meta "))
        {
            self.markup_all(&lines[at..next]);
            return next;
        }
        trim_blank_start(&mut block);
        self.nested(&block);
        if line.text.len() > end {
            self.head(line, end, true);
        } else {
            self.markup(line);
            if let Some(first) = block.first() {
                self.begin(first, true);
            }
        }
        next
    }

    /// Reads an option and its description, as `Body.option_marker` and `Body.option_list_item` do.
    fn option_item(&mut self, lines: &[Line], at: usize, end: usize, titles: bool, top: &mut bool) -> usize {
        let (mut block, next) = get_indented(lines, at, false, None, Some(end));
        trim_blank_start(&mut block);
        if block.is_empty() {
            // The line has no description, so `TransitionCorrection('text')` reads it as text.
            return self.text(lines, at, titles, top);
        }
        self.nested(&block);
        self.head(&lines[at], end, false);
        next
    }

    /// Reads a paragraph, a definition list item or a title from its first line, as the state `Text` does.
    fn text(&mut self, lines: &[Line], at: usize, titles: bool, top: &mut bool) -> usize {
        let count = lines.len();
        let Some(second) = lines.get(at + 1) else {
            // The input ends, as in `Text.eof`.
            return self.paragraph_and_literal(lines, at, at + 1, count.saturating_sub(1));
        };
        if second.blank() {
            // A blank line follows, as in `Text.blank`.
            return self.paragraph_and_literal(lines, at, at + 1, at + 1);
        }
        if second.text.starts_with(' ') {
            return self.definition_item(lines, at);
        }
        if is_adornment(&second.text) {
            // An underline follows, as in `Text.underline`.
            let title = lines[at].text.trim_end();
            let underline = second.text.trim_end();
            if !(column_width(title) > underline.len() && underline.len() < 4) {
                // Only a state machine with `match_titles` makes a section title, and the others make an error.
                if titles {
                    self.heading(&lines[at], 0);
                    *top = false;
                } else {
                    self.markup(&lines[at]);
                }
                self.markup(second);
                return at + 2;
            }
            // The underline is too short for a title, so `TransitionCorrection('text')` makes the paragraph.
        }
        // As in `Text.text`, the paragraph ends at a blank line or at an indented line.
        let mut end = at + 1;
        while end < count && !lines[end].blank() && !lines[end].text.starts_with(' ') {
            end += 1;
        }
        let start = if end < count { end } else { count - 1 };
        self.paragraph_and_literal(lines, at, end, start)
    }

    /// Reads `lines[first..end]` as a paragraph, and then a literal block when the paragraph ends with `::`.
    /// This follows `Body.paragraph` and `Text.literal_block`.
    /// `literal_start` is the line where `get_indented` starts to read the literal block.
    fn paragraph_and_literal(&mut self, lines: &[Line], first: usize, end: usize, literal_start: usize) -> usize {
        if !self.paragraph(&lines[first..end.min(lines.len())]) || end >= lines.len() {
            // At the end of the input, docutils reads the last line of the paragraph again as a quoted literal block.
            // Tersely keeps the paragraph.
            return end;
        }
        self.literal_block(lines, literal_start, end)
    }

    /// Reports whether the paragraph ends with `::`, and removes the `::` from the text of its row (`Body.paragraph`).
    /// A single `::` is no paragraph, and a `::` after a space leaves no colon.
    fn paragraph(&mut self, paragraph: &[Line]) -> bool {
        let Some(last) = paragraph.last() else {
            return false;
        };
        let text = last.text.trim_end();
        let Some(head) = text.strip_suffix("::") else {
            return false;
        };
        // The pattern `(?<!\\)(\\\\)*::$` of `Body.paragraph` needs the backslashes before `::` in pairs.
        if head.chars().rev().take_while(|&ch| ch == '\\').count() % 2 == 1 {
            return false;
        }
        let keep = if head.trim().is_empty() {
            self.markup(last);
            return true;
        } else if head.ends_with(' ') {
            head.trim_end().len()
        } else {
            head.len() + 1
        };
        if keep > last.synth
            && let Some(row) = last.row.and_then(|at| self.rows.get_mut(at))
            && row.role.is_none()
        {
            let cut = last.place(keep).min(row.text.len());
            row.text.truncate(cut);
            row.columns.truncate(cut);
        }
        true
    }

    /// Reads the indented block after a paragraph that ends with `::`, as `Text.literal_block` does.
    /// The block starts at `start`, and `end` is the line after the paragraph.
    fn literal_block(&mut self, lines: &[Line], start: usize, end: usize) -> usize {
        let (mut block, block_end) = get_indented(lines, start, false, None, None);
        trim_blank_start(&mut block);
        trim_blank_end(&mut block);
        if block.is_empty() {
            let position = if block_end > start { block_end - 1 } else { start };
            return self.quoted_literal_block(lines, position).max(end);
        }
        for line in &block {
            self.code(line);
        }
        block_end.max(end)
    }

    /// Reads lines that all start with the same punctuation as a literal block.
    /// This follows `Text.quoted_literal_block` and the state `QuotedLiteralBlock`.
    fn quoted_literal_block(&mut self, lines: &[Line], start: usize) -> usize {
        let mut at = start;
        let mut quote: Option<char> = None;
        let mut quoted = Vec::new();
        while at < lines.len() {
            let line = &lines[at];
            if line.blank() {
                if quoted.is_empty() {
                    at += 1;
                    continue;
                }
                break;
            }
            if line.text.starts_with(' ') {
                break;
            }
            let first = line.text.chars().next();
            match (quote, first) {
                (None, Some(ch)) if ch.is_ascii_punctuation() => quote = Some(ch),
                (Some(known), Some(ch)) if known == ch => {}
                _ => break,
            }
            quoted.push(at);
            at += 1;
        }
        for &index in &quoted {
            self.code(&lines[index]);
        }
        at
    }

    /// Reads a term and its definition, as `Text.indent` and `Text.definition_list_item` do.
    /// Tersely reads the term as markup, unless it holds a tag of the project.
    /// The first line of the definition starts a segment.
    fn definition_item(&mut self, lines: &[Line], at: usize) -> usize {
        let (mut block, end) = get_indented(lines, at + 1, false, None, None);
        trim_blank_start(&mut block);
        let term = &lines[at];
        let is_tag = (self.is_tag)(&term.text);
        if !is_tag {
            self.markup(term);
        }
        self.nested(&block);
        if !is_tag && let Some(first) = block.iter().find(|line| !line.blank()) {
            self.begin(first, false);
        }
        end
    }

    /// Reads a transition, the overline of a title or a short line of text, as `Body.line` and the state `Line` do.
    fn adornment(&mut self, lines: &[Line], at: usize, titles: bool, top: &mut bool) -> usize {
        let line = &lines[at];
        let marker = line.text.trim();
        if !titles {
            // This is `Body.line` without `match_titles`.
            if marker == "::" || marker.len() < 4 {
                return self.text(lines, at, titles, top);
            }
            self.markup(line);
            return at + 1;
        }
        let short = line.text.trim_end().len() < 4;
        let Some(next) = lines.get(at + 1) else {
            // The input ends, as in `Line.eof`.
            if short {
                return self.text(lines, at, titles, top);
            }
            self.markup(line);
            return at + 1;
        };
        if next.blank() {
            // A blank line follows, so the line is a transition, as in `Line.blank`.
            if short {
                return self.text(lines, at, titles, top);
            }
            self.markup(line);
            return at + 2;
        }
        if !next.text.starts_with(' ') && is_adornment(&next.text) {
            // An underline follows, as in `Line.underline`.
            if short {
                return self.text(lines, at, titles, top);
            }
            self.markup(line);
            self.markup(next);
            return at + 2;
        }
        // The lines are the overline, the title and the underline, as in `Line.text`.
        let Some(under) = lines.get(at + 2) else {
            if short {
                return self.text(lines, at, titles, top);
            }
            self.markup(line);
            self.markup(next);
            return at + 2;
        };
        let overline = line.text.trim_end();
        let underline = under.text.trim_end();
        let malformed = !is_adornment(underline) || overline != underline;
        let title_short = column_width(next.text.trim_end()) > overline.len();
        if short && (malformed || title_short) {
            return self.text(lines, at, titles, top);
        }
        self.markup(line);
        if malformed {
            self.markup(next);
        } else {
            self.heading(next, 0);
            *top = false;
        }
        self.markup(under);
        at + 3
    }

    /// Reads the rows of a grid table as markup, as `Body.grid_table_top` and `Body.isolate_grid_table` read them.
    fn grid_table(&mut self, lines: &[Line], at: usize, titles: bool, top: &mut bool) -> usize {
        let count = lines.len();
        let mut end = at;
        while end < count && !lines[end].blank() && !lines[end].text.starts_with(' ') {
            end += 1;
        }
        let mut block: Vec<String> = lines[at..end].iter().map(|line| line.text.trim().to_string()).collect();
        // A row at the left edge that starts with another character ends the table.
        // The state machine reads that row again.
        if let Some(bad) = block.iter().position(|row| !row.starts_with(['+', '|'])) {
            block.truncate(bad);
            end = at + bad;
        }
        let Some(bottom) = block.last() else {
            return self.text(lines, at, titles, top);
        };
        if !GRID_TOP_RE.is_match(bottom) {
            // The rows below the bottom border end the table.
            // The state machine reads those rows again.
            if let Some(found) = (2..block.len().saturating_sub(1)).rev().find(|&row| GRID_TOP_RE.is_match(&block[row]))
            {
                end = (at + found + 1).saturating_sub(2).max(at + 1);
            }
        }
        self.markup_all(&lines[at..end]);
        end
    }

    /// Reads the rows of a simple table as markup.
    /// This follows `Body.simple_table_top` and `Body.isolate_simple_table`.
    fn simple_table(&mut self, lines: &[Line], at: usize) -> usize {
        let limit = lines.len() - 1;
        let top_len = lines[at].text.trim().len();
        let mut found = 0;
        let mut found_at = None;
        let mut index = at + 1;
        let mut end = None;
        while index <= limit {
            let line = &lines[index].text;
            if SIMPLE_BORDER_RE.is_match(line) {
                if line.trim().len() != top_len {
                    end = Some(index + 1);
                    break;
                }
                found += 1;
                found_at = Some(index);
                if found == 2 || index == limit || lines[index + 1].blank() {
                    end = Some(index + 1);
                    break;
                }
            }
            index += 1;
        }
        let end = end.unwrap_or_else(|| match found_at {
            Some(last) if found > 0 => last + 1,
            _ => lines.len(),
        });
        self.markup_all(&lines[at..end]);
        end
    }

    /// Reads an explicit markup construct, as `Body.explicit_markup` and `Body.explicit_construct` do.
    fn explicit_markup(&mut self, lines: &[Line], at: usize) -> usize {
        let line = &lines[at];
        let text = line.text.as_str();
        if let Some(found) = FOOTNOTE_RE.find(text).or_else(|| CITATION_RE.find(text)) {
            // This is `Body.footnote` or `Body.citation`.
            let (mut block, end) = get_indented(lines, at, false, None, Some(found.end()));
            trim_blank_start(&mut block);
            self.nested(&block);
            self.head(line, found.end(), false);
            return end;
        }
        if let Some(found) = TARGET_RE.find(text)
            && text[found.end()..].chars().next().is_some_and(|next| next != ' ')
        {
            return self.hyperlink_target(lines, at, found.end());
        }
        if let Some(found) = SUBSTITUTION_RE.find(text)
            && text[found.end()..].chars().next().is_some_and(|next| next != ' ')
        {
            return self.substitution_definition(lines, at, found.end());
        }
        if let Some(caps) = DIRECTIVE_RE.captures(text) {
            let end = caps.get(0).map_or(0, |whole| whole.end());
            let name = caps.get(1).map_or("", |found| found.as_str()).to_lowercase();
            return self.directive(lines, at, &name, end);
        }
        self.comment(lines, at, at, EXPLICIT_RE.find(text).map_or(2, |found| found.end()))
    }

    /// Reads a comment as markup, as `Body.comment` does.
    /// `from` is the line where the block starts, and `end` is the end of the marker in that line.
    fn comment(&mut self, lines: &[Line], at: usize, from: usize, end: usize) -> usize {
        let line = &lines[from];
        let next_blank = lines.get(from + 1).is_none_or(Line::blank);
        if next_blank && line.text.get(end..).is_none_or(|rest| rest.trim().is_empty()) {
            // An empty comment ("A tiny but practical wart.").
            self.markup_all(&lines[at..=from]);
            return from + 1;
        }
        let (mut block, next) = get_indented(lines, from, false, None, Some(end));
        trim_blank_end(&mut block);
        self.markup_all(&lines[at..=from]);
        self.markup_all(&block);
        next
    }

    /// Reads a hyperlink target, which ends at a blank line, as `Body.hyperlink_target` does.
    /// A target with no colon after its name raises `MarkupError`.
    /// A comment then starts at the last line of the block.
    fn hyperlink_target(&mut self, lines: &[Line], at: usize, end: usize) -> usize {
        let (block, next) = get_indented(lines, at, true, None, Some(end));
        let mut escaped = String::new();
        let mut valid = false;
        for line in &block {
            escaped.push_str(&line.text);
            if TARGET_NAME_RE.is_match(&escaped).unwrap_or(false) {
                valid = true;
                break;
            }
        }
        if valid {
            self.markup_all(&block);
            self.markup(&lines[at]);
            return next;
        }
        self.comment(lines, at, next - 1, 3)
    }

    /// Reads a substitution definition, as `Body.substitution_def` does.
    /// Only an embedded directive makes a substitution, and `replace` holds text.
    fn substitution_definition(&mut self, lines: &[Line], at: usize, end: usize) -> usize {
        let line = &lines[at];
        let text = line.text.as_str();
        let bytes = text.as_bytes();
        let mut close = None;
        for (index, &byte) in bytes.iter().enumerate().skip(end + 1) {
            let before = bytes[index - 1];
            let after = bytes.get(index + 1);
            if byte == b'|' && !matches!(before, b' ' | b'\\') && after.is_none_or(|&next_byte| next_byte == b' ') {
                close = Some(index + 1);
                break;
            }
        }
        if let Some(close) = close {
            let rest = &text[close..];
            let lead = rest.len() - rest.trim_start().len();
            if let Some(found) = EMBEDDED_RE.captures(&rest[lead..])
                && found.get(1).is_some_and(|name| name.as_str().eq_ignore_ascii_case("replace"))
            {
                let start = close + lead + found.get(0).map_or(0, |whole| whole.end());
                let (mut block, next) = get_indented(lines, at, false, None, Some(start));
                trim_blank_start(&mut block);
                if !block.is_empty() {
                    self.nested(&block);
                    self.head(line, start, false);
                    return next;
                }
            }
        }
        let (block, next) = get_indented(lines, at, false, None, Some(end));
        self.markup(line);
        self.markup_all(&block);
        next
    }

    /// Reads a directive, as `Body.directive`, `Body.run_directive` and `Body.parse_directive_block` do.
    fn directive(&mut self, lines: &[Line], at: usize, name: &str, end: usize) -> usize {
        let spec = spec_of(name);
        let line = &lines[at];
        let (indented, next) = get_indented(lines, at, false, None, Some(end));
        let Some(parsed) = Self::parse_directive_block(indented, &spec) else {
            // A `MarkupError` makes an error message that holds the block as a literal block.
            self.markup_all(&lines[at..next]);
            return next;
        };
        if parsed.head_blank {
            self.markup(line);
        }
        match spec.argument {
            Argument::Markup => self.markup_all(&parsed.arguments),
            Argument::Prose => {
                if let Some(first) = parsed.arguments.first() {
                    // `Rubric.run` makes the title of a rubric, which `rubric.html` renders as a heading.
                    if name == "rubric" {
                        self.heading(first, 0);
                    } else {
                        self.head(first, 0, false);
                    }
                }
            }
            Argument::Version => {
                if let Some(first) = parsed.arguments.first() {
                    let word = VERSION_RE.find(&first.text).map_or(first.text.len(), |found| found.end());
                    self.head(first, word, false);
                }
            }
        }
        self.markup_all(&parsed.options);
        match spec.body {
            Body::Prose => {
                self.body(&parsed.content, false, spec.python_object);
                if let Some(first) = parsed.content.first()
                    && first.row == line.row
                {
                    self.head(first, 0, false);
                }
            }
            Body::Code => {
                for content in &parsed.content {
                    self.code(content);
                }
            }
            Body::Markup => self.markup_all(&parsed.content),
        }
        next
    }

    /// Splits the block of a directive into its argument, its options and its content (`Body.parse_directive_block`).
    /// It returns `None` where docutils raises `MarkupError`.
    fn parse_directive_block(mut indented: Vec<Line>, spec: &Spec) -> Option<Parsed> {
        let head_blank = indented.first().is_some_and(Line::blank);
        if head_blank {
            indented.remove(0);
        }
        trim_blank_end(&mut indented);
        let has_arguments = spec.required > 0 || spec.optional > 0;
        let has_options = !matches!(spec.options, Options::None);
        let (mut arguments, mut content, mut split) = (Vec::new(), indented.clone(), 0);
        if !indented.is_empty() && (has_arguments || has_options) {
            split = indented.iter().position(Line::blank).unwrap_or(indented.len());
            arguments = indented[..split].to_vec();
            content = indented.get(split + 1..).unwrap_or_default().to_vec();
        }
        let mut options = Vec::new();
        if has_options
            && let Some(first) = arguments.iter().position(|line| FIELD_RE.is_match(&line.text).unwrap_or(false))
        {
            options = arguments.split_off(first);
            if !Self::valid_options(&options, spec.options) {
                return None;
            }
        }
        if !arguments.is_empty() && !has_arguments {
            content = arguments.drain(..).chain(indented[split..].iter().cloned()).collect();
        }
        trim_blank_start(&mut content);
        if has_arguments {
            let words = arguments.iter().flat_map(|line| line.text.split_whitespace()).count();
            if words < spec.required || (words > spec.required + spec.optional && !spec.final_whitespace) {
                return None;
            }
        }
        if !content.is_empty() && spec.content == Content::No {
            return None;
        }
        // The directive `raw` takes its text from a file or from a URL when an option names one.
        let from_outside = options.iter().any(|line| line.text.starts_with(":file:") || line.text.starts_with(":url:"));
        if content.is_empty() && spec.content == Content::Required && !from_outside {
            return None;
        }
        Some(Parsed { head_blank, arguments, options, content })
    }

    /// Reports whether the options are a field list of known names that no other line follows.
    /// This follows `Body.parse_extension_options`.
    fn valid_options(options: &[Line], allowed: Options) -> bool {
        let mut at = 0;
        while at < options.len() {
            let text = options[at].text.as_str();
            let Ok(Some(found)) = FIELD_RE.find(text) else {
                return false;
            };
            let name = field_name(&text[..found.end()]).to_lowercase();
            // The name of an option is one word (`extract_extension_options` in `docutils/utils/__init__.py`).
            if name.split_whitespace().count() != 1 {
                return false;
            }
            if let Options::Names(names) = allowed
                && !names.contains(&name.as_str())
            {
                return false;
            }
            at += 1;
            while at < options.len() && options[at].text.starts_with(' ') {
                at += 1;
            }
        }
        true
    }
}

/// This struct holds the parts of the block of a directive.
struct Parsed {
    /// This flag is true when the directive line holds no text after the directive name.
    head_blank: bool,
    arguments: Vec<Line>,
    options: Vec<Line>,
    content: Vec<Line>,
}
