// SPDX-License-Identifier: MIT AND BSD-2-Clause
//! This module implements the recognition of sections in `sphinx/ext/napoleon/docstring.py` (Sphinx 9.2.0).
//!
//! Napoleon converts a docstring in the Google or the NumPy style into reStructuredText before docutils reads it.
//! The reader converts nothing.
//! It ports what decides the extent of each part.
//! That is the headers of the sections, where a section ends, the split of a field at its colon and the lines of its
//! description.
//! Then it assigns each part the kind that docutils assigns to the converted text (`docstring/README.md`).
//! The header, the name and the type are markup, and a description or the body of an admonition is prose.
//! Napoleon reads a description as a docstring of its own, so the reader does the same.
//! The text outside the sections passes to the parser of docutils unchanged.
//! The default settings of napoleon apply, because the reader reads no `conf.py`.

use std::collections::VecDeque;
use std::ops::Range;
use std::sync::LazyLock;

use fancy_regex::Regex;

use crate::parse::ir::blocks::Block;
use crate::parse::ir::map::Scope;
use crate::parse::line_opening;
use crate::parse::pytext::{Cell, Line, Tab, is_blank, is_space, lstrip};
use crate::parse::rst::inliner::{self, Text};
use crate::parse::rst::statemachine::{Machine, Node, StringList};
use crate::parse::rst::states::{FieldMode, Memo, Opener, State};

#[expect(clippy::expect_used, reason = "compiled once from a static literal pattern")]
fn compile(pattern: &str) -> Regex {
    Regex::new(pattern).expect("valid static fancy-regex")
}

/// This regex corresponds to `_directive_regex` of `docstring.py`.
/// This regex matches a line that opens a directive.
/// Python's `\S` is the complement of its `\s`, so it excludes `\x1c` to `\x1f`, which `\S` of Rust matches.
static DIRECTIVE_RE: LazyLock<Regex> = LazyLock::new(|| compile(r"\A\.\. [^\s\x1c-\x1f]+::"));

/// This regex corresponds to `_google_section_regex`.
/// It matches a line of words and whitespace that ends with a colon.
/// Python writes `\w` for a letter, a digit or an underscore, and `\s` for whitespace.
static GOOGLE_SECTION_RE: LazyLock<Regex> =
    LazyLock::new(|| compile(r"\A(?:[\s\x1c-\x1f]|[\p{L}\p{N}_])+:[\s\x1c-\x1f]*\z"));

/// This regex corresponds to `_numpy_section_regex`, which matches the underline of a section.
static NUMPY_SECTION_RE: LazyLock<Regex> = LazyLock::new(|| compile(r#"\A[=\-`:'"~^_*+#<>]{2,}[\s\x1c-\x1f]*\z"#));

/// This regex corresponds to `_single_colon_regex`, which matches a colon with no colon next to it.
static SINGLE_COLON_RE: LazyLock<Regex> = LazyLock::new(|| compile(r"(?<!:):(?!:)"));

/// This regex corresponds to `_xref_or_code_regex`, which matches a role, an inline literal or a link.
/// A role, an inline literal or a link hides the colons in it.
static XREF_OR_CODE_RE: LazyLock<Regex> = LazyLock::new(|| {
    compile(
        r"((?::(?:[a-zA-Z0-9]+[\-_+:.])*[a-zA-Z0-9]+:`.+?`)|(?:``.+?``)|(?::meta .+:.*)|(?:`.+?[\s\x1c-\x1f]*(?<!\x00)<.*?>`))",
    )
});

/// This regex corresponds to `_bullet_list_regex`, which matches a line that opens a bullet list.
static BULLET_LIST_RE: LazyLock<Regex> = LazyLock::new(|| compile(r"\A(\*|\+|\-)([\s\x1c-\x1f]+\S|[\s\x1c-\x1f]*\z)"));

/// This regex corresponds to `_enumerated_list_regex`, which matches a line that opens an enumerated list.
/// Python writes `(?(paren)\)|\.)` to close a parenthesis that opened, and the two alternatives here say the same.
static ENUMERATED_LIST_RE: LazyLock<Regex> = LazyLock::new(|| {
    compile(
        r"\A(?:\((?:\d+|#|[ivxlcdm]+|[IVXLCDM]+|[a-zA-Z])\)|(?:\d+|#|[ivxlcdm]+|[IVXLCDM]+|[a-zA-Z])\.)([\s\x1c-\x1f]+\S|[\s\x1c-\x1f]*\z)",
    )
});

/// This regex corresponds to `_name_rgx` of `GoogleDocstring`.
/// It matches the name of an item of `See Also`, with an optional role.
/// The pattern of Python has the flag `re.VERBOSE`, which excludes the space before `(?P<name2>` from the pattern.
static NAME_RE: LazyLock<Regex> = LazyLock::new(|| {
    compile(
        r"\A[\s\x1c-\x1f]*((?::(?P<role>\S+):)?`(?P<name>~?[a-zA-Z0-9_.-]+)`|(?P<name2>~?[a-zA-Z0-9_.-]+))[\s\x1c-\x1f]*",
    )
});

/// This enum selects which Napoleon parser grammar applies to a docstring.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Dialect {
    Google,
    Numpy,
}

/// This enum selects whether `Sink::description` applies `_fix_field_desc`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FieldDescMode {
    Fix,
    Keep,
}

/// This enum is what a section does with its lines.
/// The kinds follow the methods of `GoogleDocstring._sections`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Section {
    /// This variant covers the sections of fields.
    /// `_parse_parameters_section` and its kin, `_parse_raises_section` and `_parse_methods_section` parse them.
    /// `emits_when_empty` indicates whether the converted text contains a line when the section has no field.
    /// `field_desc_mode` indicates whether the description meets `_fix_field_desc`.
    /// `_format_field` and `_format_docutils_params` call it.
    /// `_parse_raises_section` and `_parse_methods_section` do not.
    Fields { emits_when_empty: bool, field_desc_mode: FieldDescMode },
    /// This variant covers `_parse_returns_section` and `_parse_yields_section`.
    Returns,
    /// This variant covers `_parse_admonition`.
    Admonition,
    /// This variant covers `_parse_generic_section` for `Example`, `Examples`, `Notes` and `References`.
    /// The header is markup, as the header of every section is.
    Rubric,
    /// This variant covers `_parse_see_also_section`, which differs between the styles.
    SeeAlso,
}

/// Reports whether `name`, in lowercase, is the name of a section.
pub(super) fn is_section(name: &str) -> bool {
    section_of(name).is_some()
}

/// Returns what the section `name` does, or `None` for a name that is not a section.
/// `name` is in lowercase, as the keys of `GoogleDocstring._sections` are.
fn section_of(name: &str) -> Option<Section> {
    Some(match name {
        "args" | "arguments" | "parameters" | "other parameters" | "receive" | "receives" | "keyword args"
        | "keyword arguments" => Section::Fields { emits_when_empty: true, field_desc_mode: FieldDescMode::Fix },
        "attributes" | "warn" | "warns" => {
            Section::Fields { emits_when_empty: false, field_desc_mode: FieldDescMode::Fix }
        }
        "methods" | "raise" | "raises" => {
            Section::Fields { emits_when_empty: false, field_desc_mode: FieldDescMode::Keep }
        }
        "return" | "returns" | "yield" | "yields" => Section::Returns,
        "attention" | "caution" | "danger" | "error" | "hint" | "important" | "note" | "tip" | "todo" | "warning"
        | "warnings" => Section::Admonition,
        "example" | "examples" | "notes" | "references" => Section::Rubric,
        "see also" => Section::SeeAlso,
        _ => return None,
    })
}

/// This struct passes the parts of a docstring to the parser of docutils.
pub(super) struct Sink<'m> {
    pub(super) memo: &'m mut Memo,
    /// This is true for the top-level docstring in the file, whose titles open sections.
    pub(super) is_top_level: bool,
    /// This field is the depth of the sections of the docstring, which the machine of the document tracks.
    pub(super) depth: usize,
}

impl Sink<'_> {
    /// Passes lines to the parser of docutils.
    /// The lines of the docstring itself form a document with titles and info fields.
    /// The lines of a description or of an admonition form a body that has neither.
    fn text(&mut self, lines: Vec<Line>) {
        if lines.is_empty() {
            return;
        }
        let is_top_level = self.is_top_level;
        let mut machine = Machine::new(&mut *self.memo, State::Body);
        if is_top_level {
            machine.match_titles = true;
            machine.node = Node::Section;
            machine.field_mode = FieldMode::Info;
            machine.depth = self.depth;
        }
        machine.run(StringList::new(lines), 0);
        if is_top_level {
            self.depth = machine.depth;
        }
    }

    /// Reads the lines of a description as a docstring of its own, as `self.__class__(_descs, ...)` does.
    /// So a description contains a section where napoleon recognizes one.
    /// `GoogleDocstring._consume_field` (`ext/napoleon/docstring.py`, line 481) performs that call for each field.
    /// `_consume_returns_section` (line 537), `_consume_inline_attribute` (line 527) and
    /// `NumpyDocstring._consume_field` (line 1232) perform it for the other descriptions.
    /// `field_desc_mode` indicates whether the section calls `_fix_field_desc` for the description.
    fn description(&mut self, lines: Vec<Line>, dialect: Dialect, field_desc_mode: FieldDescMode) {
        let lines = strip_empty(lines);
        if !lines.iter().any(|line| !line.text.is_empty()) {
            return;
        }
        let lines = match field_desc_mode {
            FieldDescMode::Fix => fix_field_desc(lines),
            FieldDescMode::Keep => lines,
        };
        // A description that contains a section contains descriptions again, and each one is a level of nesting.
        if !self.memo.descend(Opener::of(&lines[0])) {
            return;
        }
        let mut nested = Sink { memo: &mut *self.memo, is_top_level: false, depth: 0 };
        read(&mut nested, lines, dialect);
        self.memo.ascend();
    }

    /// Reads the lines of the body of an admonition, as the content of a directive.
    /// Napoleon reads no section there: `_parse_admonition` (`ext/napoleon/docstring.py`, line 863) obtains the lines
    /// from `_consume_to_next_section` and passes them to `_format_admonition`, and neither creates a new docstring.
    /// `_parse_generic_section` (line 928) does the same for the body of `Example`, `Notes` and `References`.
    fn body(&mut self, lines: Vec<Line>) {
        let mut nested = Sink { memo: &mut *self.memo, is_top_level: false, depth: 0 };
        nested.text(lines);
    }
}

/// Reads the lines `lines` of the docstring of a variable, and passes its description to `sink`.
/// It ports `_parse` for `what` in `attribute`, `data` and `property`, with `_parse_attribute_docstring` and
/// `_consume_inline_attribute` (`ext/napoleon/docstring.py`, lines 868 and 527).
/// The text before the first colon of the first line is the type, and it stays `Dropped`.
/// With no colon, or nothing after it, the first line is all description.
pub(super) fn read_attribute(sink: &mut Sink<'_>, lines: Vec<Line>, dialect: Dialect) {
    let mut doc = Doc {
        lines: lines.into_iter().map(|line| line.rstrip()).collect(),
        dialect,
        in_section: false,
        section_indent: 0,
    };
    doc.consume_empty();
    // `self._lines.next()` raises `StopIteration` on a docstring with no line, and `_parse` suppresses it.
    let Some(line) = doc.lines.pop_front() else {
        return;
    };
    let partition = Doc::partition_field_on_colon(&line);
    let first = match partition.colon_offset {
        Some(_) if !partition.after.text.is_empty() => partition.after,
        // Because of `_type, _desc = _desc, _type` and `_desc += colon`, the text before the colon and the colon are
        // the description.
        Some(colon_offset) => {
            let mut text = partition.before;
            text.text.push(':');
            text.cells.push(line.cells[colon_offset]);
            text
        }
        None => partition.before,
    };
    let mut desc = vec![first];
    let rest: Vec<Line> = doc.lines.drain(..).collect();
    desc.extend(Doc::dedent(rest));
    sink.description(desc, dialect, FieldDescMode::Fix);
}

/// Reads the lines `lines` of a docstring, and passes each part to `sink`.
/// It ports `GoogleDocstring.__init__` (`ext/napoleon/docstring.py`, line 329) and `_parse`, and `NumpyDocstring` for
/// `Dialect::Numpy`.
pub(super) fn read(sink: &mut Sink<'_>, lines: Vec<Line>, dialect: Dialect) {
    let mut doc = Doc {
        // `fix_field_desc` indents empty lines by four spaces before calling `read`.
        // `Doc` checks emptiness with `is_empty`, so `rstrip` clears those lines.
        lines: lines.into_iter().map(|line| line.rstrip()).collect(),
        dialect,
        in_section: false,
        section_indent: 0,
    };
    // `_parse` starts with the blank lines, which the parsed lines contain when there are some.
    let mut has_parsed_lines = !doc.consume_empty().is_empty();
    // The lines of the text between sections reach docutils together, as they do in the converted text.
    let mut pending_lines: Vec<Line> = Vec::new();
    while !doc.lines.is_empty() {
        if doc.is_section_header() {
            let section = doc.consume_section_header();
            doc.in_section = true;
            doc.section_indent = doc.get_current_indent(0);
            let has_section_output = if DIRECTIVE_RE.is_match(&section.text).unwrap_or(false) {
                // A directive line is a section of its own, and the lines of the section follow it as text.
                pending_lines.push(section);
                pending_lines.extend(doc.consume_to_next_section());
                true
            } else {
                sink.text(std::mem::take(&mut pending_lines));
                doc.parse_section(sink, &section)
            };
            doc.in_section = false;
            doc.section_indent = 0;
            has_parsed_lines |= has_section_output;
        } else if has_parsed_lines {
            pending_lines.extend(doc.consume_to_next_section());
        } else {
            pending_lines.extend(doc.consume_contiguous());
            pending_lines.extend(doc.consume_empty());
            has_parsed_lines = true;
        }
    }
    sink.text(pending_lines);
}

/// This struct is the result of splitting a field line on its first visible single colon.
struct ColonPartition {
    before: Line,
    colon_offset: Option<usize>,
    after: Line,
}

/// This struct marks one slice of a field line as either visible text or hidden inside a role, literal, or link.
struct PartitionSegment {
    range: Range<usize>,
    is_hidden: bool,
}

/// This struct is the state of `GoogleDocstring` and `NumpyDocstring`.
/// It stores the lines that remain and where a section is.
struct Doc {
    lines: VecDeque<Line>,
    dialect: Dialect,
    in_section: bool,
    section_indent: usize,
}

impl Doc {
    /// Ports `Deque.get`.
    /// `get` returns the line `n` ahead, or `None` for the sentinel past the end.
    fn get(&self, n: usize) -> Option<&Line> {
        self.lines.get(n)
    }

    /// Ports `_get_indent` (`ext/napoleon/docstring.py`, line 733).
    /// `get_indent` returns the number of whitespace characters at the start of the line.
    fn get_indent(text: &str) -> usize {
        text.chars().take_while(|&c| is_space(c)).count()
    }

    /// Ports `_get_current_indent`.
    /// `get_current_indent` returns the indent of the first line that is not empty, starting at `peek_ahead`.
    fn get_current_indent(&self, peek_ahead: usize) -> usize {
        self.lines
            .iter()
            .skip(peek_ahead)
            .find(|line| !line.text.is_empty())
            .map_or(0, |line| Self::get_indent(&line.text))
    }

    /// Ports `_is_indented` (`ext/napoleon/docstring.py`, line 757).
    fn is_indented(text: &str, indent: usize) -> bool {
        for (i, c) in text.chars().enumerate() {
            if i >= indent {
                return true;
            }
            if !is_space(c) {
                return false;
            }
        }
        false
    }

    /// Ports `_get_min_indent` (`ext/napoleon/docstring.py`, line 745).
    fn get_min_indent(lines: &[Line]) -> usize {
        lines.iter().filter(|line| !line.text.is_empty()).map(|line| Self::get_indent(&line.text)).min().unwrap_or(0)
    }

    /// Ports `_get_initial_indent` (`ext/napoleon/docstring.py`, line 739).
    fn get_initial_indent(lines: &[Line]) -> usize {
        lines.iter().find(|line| !line.text.is_empty()).map_or(0, |line| Self::get_indent(&line.text))
    }

    /// Ports `_dedent` (`ext/napoleon/docstring.py`, line 589) without `full`.
    /// This method removes the least indent from each line.
    fn dedent(lines: Vec<Line>) -> Vec<Line> {
        let min_indent = Self::get_min_indent(&lines);
        lines.into_iter().map(|line| line.drop_chars(min_indent)).collect()
    }

    /// Ports `_is_list` (`ext/napoleon/docstring.py`, line 765).
    fn is_list(lines: &[Line]) -> bool {
        let Some(first) = lines.first() else {
            return false;
        };
        if BULLET_LIST_RE.is_match(&first.text).unwrap_or(false)
            || ENUMERATED_LIST_RE.is_match(&first.text).unwrap_or(false)
        {
            return true;
        }
        if lines.len() < 2 || first.text.ends_with("::") {
            return false;
        }
        let indent = Self::get_indent(&first.text);
        let next_indent =
            lines[1..].iter().find(|line| !line.text.is_empty()).map_or(indent, |line| Self::get_indent(&line.text));
        next_indent > indent
    }

    /// Ports `_is_section_header` (`ext/napoleon/docstring.py`, line 782) of `GoogleDocstring` and of `NumpyDocstring`.
    /// The test does not strip the line, so an indented header is a header only inside a description.
    fn is_section_header(&self) -> bool {
        let Some(first) = self.get(0) else {
            return false;
        };
        let section = first.text.to_lowercase();
        if self.dialect == Dialect::Numpy {
            let underline = self.get(1);
            if section_of(&section).is_some()
                && let Some(underline) = underline
            {
                return NUMPY_SECTION_RE.is_match(&underline.text).unwrap_or(false);
            }
            return self.is_directive_section(&section);
        }
        if GOOGLE_SECTION_RE.is_match(&section).unwrap_or(false) && section_of(section.trim_matches(':')).is_some() {
            let header_indent = Self::get_indent(&section);
            let section_indent = self.get_current_indent(1);
            return section_indent > header_indent;
        }
        false
    }

    /// Ports the second branch of `_is_section_header`: a directive of `_directive_sections` opens a section.
    /// Only `NumpyDocstring` has such a directive, `.. index::`.
    fn is_directive_section(&self, section: &str) -> bool {
        self.dialect == Dialect::Numpy
            && DIRECTIVE_RE.is_match(section).unwrap_or(false)
            && section.starts_with(".. index::")
    }

    /// Ports `_is_section_break` (`ext/napoleon/docstring.py`, line 796) of `GoogleDocstring` and of `NumpyDocstring`.
    fn is_section_break(&self) -> bool {
        let Some(line) = self.get(0) else {
            return true;
        };
        if self.is_section_header() {
            return true;
        }
        if self.dialect == Dialect::Numpy {
            // `Deque.get` returns a sentinel for a missing line, and a sentinel is not empty.
            let is_second_empty = self.get(1).is_some_and(|second| second.text.is_empty());
            if line.text.is_empty() && is_second_empty {
                return true;
            }
        }
        self.in_section && !line.text.is_empty() && !Self::is_indented(&line.text, self.section_indent)
    }

    /// Ports `_consume_empty` (`ext/napoleon/docstring.py`, line 473).
    fn consume_empty(&mut self) -> Vec<Line> {
        let mut lines = Vec::new();
        while self.get(0).is_some_and(|line| line.text.is_empty()) {
            lines.extend(self.lines.pop_front());
        }
        lines
    }

    /// Ports `_consume_contiguous` (`ext/napoleon/docstring.py`, line 467).
    fn consume_contiguous(&mut self) -> Vec<Line> {
        let mut lines = Vec::new();
        while self.get(0).is_some_and(|line| !line.text.is_empty()) && !self.is_section_header() {
            lines.extend(self.lines.pop_front());
        }
        lines
    }

    /// Ports `_consume_to_next_section` (`ext/napoleon/docstring.py`, line 582).
    /// It drops the empty lines before the text, because `self._consume_empty()` runs first and its result is unused
    /// (`docstring.py`, line 583).
    /// It retains the empty lines after the text.
    fn consume_to_next_section(&mut self) -> Vec<Line> {
        self.consume_empty();
        let mut lines = Vec::new();
        while !self.is_section_break() {
            lines.extend(self.lines.pop_front());
        }
        lines.extend(self.consume_empty());
        lines
    }

    /// Ports `_consume_indented_block` (`ext/napoleon/docstring.py`, line 457).
    fn consume_indented_block(&mut self, indent: usize) -> Vec<Line> {
        let mut lines = Vec::new();
        while !self.is_section_break()
            && self.get(0).is_none_or(|line| line.text.is_empty() || Self::is_indented(&line.text, indent))
        {
            lines.extend(self.lines.pop_front());
        }
        lines
    }

    /// Ports `_consume_section_header` (`ext/napoleon/docstring.py`, line 569) of `GoogleDocstring` and of
    /// `NumpyDocstring`.
    /// It returns the line of the header.
    /// In the NumPy style, it also consumes the underline.
    fn consume_section_header(&mut self) -> Line {
        let section = self.lines.pop_front().unwrap_or_default();
        if self.dialect == Dialect::Numpy {
            if !DIRECTIVE_RE.is_match(&section.text).unwrap_or(false) {
                self.lines.pop_front();
            }
            return section;
        }
        // When what remains is a section, `section.strip(':')` of the original drops the colons at both ends.
        let stripped = section.text.trim_matches(':');
        if section_of(&stripped.to_lowercase()).is_some() {
            let start = section.text.len() - section.text.trim_start_matches(':').len();
            return section.slice(start, start + stripped.len());
        }
        section
    }

    /// Ports `_partition_field_on_colon` (`ext/napoleon/docstring.py`, line 1050).
    /// It splits the line at the first colon that no role, literal or link hides and no other colon touches.
    /// It returns the text before the colon and the text after it, each without whitespace at its ends.
    /// It also returns the byte offset of the colon, which is `None` when no colon was there.
    fn partition_field_on_colon(line: &Line) -> ColonPartition {
        let text = &line.text;
        let mut start = 0;
        let mut segments: Vec<PartitionSegment> = Vec::new();
        for xref in XREF_OR_CODE_RE.find_iter(text).flatten() {
            segments.push(PartitionSegment { range: start..xref.start(), is_hidden: false });
            segments.push(PartitionSegment { range: xref.start()..xref.end(), is_hidden: true });
            start = xref.end();
        }
        segments.push(PartitionSegment { range: start..text.len(), is_hidden: false });
        for segment in segments {
            if segment.is_hidden {
                continue;
            }
            if let Ok(Some(colon_match)) = SINGLE_COLON_RE.find(&text[segment.range.clone()]) {
                let colon_offset = segment.range.start + colon_match.start();
                return ColonPartition {
                    before: line.slice(0, colon_offset).strip(),
                    colon_offset: Some(colon_offset),
                    after: line.slice_from(colon_offset + 1).strip(),
                };
            }
        }
        ColonPartition { before: line.strip(), colon_offset: None, after: Line::default() }
    }

    /// Ports `_consume_field` (`ext/napoleon/docstring.py`, line 481) for the lines of the description.
    /// The name and the type are markup, so the function retains only the description.
    /// The Google style starts the description after the colon of the first line.
    /// The NumPy style starts it on the next line.
    fn consume_field(&mut self) -> Vec<Line> {
        let line = self.lines.pop_front().unwrap_or_default();
        let mut desc = Vec::new();
        if self.dialect == Dialect::Google {
            let partition = Self::partition_field_on_colon(&line);
            desc.push(partition.after);
        }
        let indent = Self::get_indent(&line.text) + 1;
        desc.extend(Self::dedent(self.consume_indented_block(indent)));
        desc
    }

    /// Ports `_consume_fields` (`ext/napoleon/docstring.py`, line 514).
    /// `consume_fields` returns the description of each field of a section.
    /// A field with several names (`x, y (int): ...`) produces one description.
    /// `_consume_fields` creates one field for each name, with the same description.
    /// The reader emits the text once.
    fn consume_fields(&mut self) -> Vec<Vec<Line>> {
        self.consume_empty();
        let mut fields = Vec::new();
        while !self.is_section_break() {
            fields.push(self.consume_field());
        }
        fields
    }

    /// Ports `_consume_returns_section` (`ext/napoleon/docstring.py`, line 537) of `GoogleDocstring`.
    /// In the Google style, the returns section contains one field.
    /// The text before the first colon is the type.
    /// Without a colon, the entire section is the description.
    /// The NumPy style reads fields instead.
    fn consume_returns_section(&mut self) -> Vec<Vec<Line>> {
        if self.dialect == Dialect::Numpy {
            return self.consume_fields();
        }
        let lines = Self::dedent(self.consume_to_next_section());
        let Some(first) = lines.first() else {
            return Vec::new();
        };
        let partition = Self::partition_field_on_colon(first);
        if partition.colon_offset.is_none() {
            return vec![lines];
        }
        let is_after_empty = partition.after.text.is_empty();
        let mut desc = Vec::new();
        if !is_after_empty {
            desc.push(partition.after);
        }
        desc.extend(lines.into_iter().skip(1));
        // With no text after the colon, the first line of the description retains its indent.
        // `_format_block` writes that line after `:returns: ` (`ext/napoleon/docstring.py`, line 632).
        // The field marker consumes the whitespace before that line, so the line opens the paragraph of the field.
        if is_after_empty && let Some(first) = desc.first_mut() {
            *first = first.slice_from(first.text.len() - lstrip(&first.text).len());
        }
        vec![desc]
    }

    /// Removes the directives of Tersely at the indent of the fields from the lines of the section.
    /// It passes each directive to the parser of docutils, which reads comments.
    /// Napoleon does not recognize these directives and reads each one as a field, an item or a description.
    /// So this method runs before the ported methods, which then read the section as if it had no directive.
    fn extract_tersely_directives(&mut self, sink: &mut Sink<'_>) {
        // In the NumPy style, `is_section_break` reads two blank lines below the header as the end of the section.
        self.consume_empty();
        let mut section_lines = Vec::new();
        while !self.is_section_break()
            && let Some(line) = self.lines.pop_front()
        {
            if Self::get_indent(&line.text) != self.section_indent || !is_tersely_directive(&line) {
                section_lines.push(line);
                continue;
            }
            sink.body(vec![line.strip()]);
            // Two blank lines end a section of the NumPy style, so the blank lines around the directive become one.
            let follows_blank_line = section_lines.last().is_none_or(|last| last.text.is_empty());
            if follows_blank_line && !self.is_section_break() && self.get(0).is_some_and(|next| next.text.is_empty()) {
                self.lines.pop_front();
            }
        }
        for line in section_lines.into_iter().rev() {
            self.lines.push_front(line);
        }
    }

    /// Runs the method of the section `header`, which `_parse` finds in `_sections`.
    /// It returns whether the converted text of napoleon contains a line, which `_parse` tests with `_parsed_lines`.
    fn parse_section(&mut self, sink: &mut Sink<'_>, header: &Line) -> bool {
        let Some(section) = section_of(&header.text.to_lowercase()) else {
            return false;
        };
        let dialect = self.dialect;
        if matches!(section, Section::Fields { .. } | Section::Returns)
            || (section == Section::SeeAlso && dialect == Dialect::Numpy)
        {
            self.extract_tersely_directives(sink);
        }
        match section {
            Section::Fields { emits_when_empty, field_desc_mode } => {
                // `Methods` and `Raises` read the line of a field as a name only, and the name is markup all the same.
                let fields = self.consume_fields();
                let has_output = emits_when_empty || !fields.is_empty();
                for desc in fields {
                    sink.description(desc, dialect, field_desc_mode);
                }
                has_output
            }
            Section::Returns => {
                let fields = self.consume_returns_section();
                let has_output = !fields.is_empty();
                for desc in fields {
                    sink.description(desc, dialect, FieldDescMode::Fix);
                }
                has_output
            }
            Section::Admonition => {
                let lines = self.consume_to_next_section();
                sink.body(admonition_body(lines));
                true
            }
            Section::Rubric => {
                let lines = Self::dedent(strip_empty(self.consume_to_next_section()));
                sink.text(lines);
                true
            }
            Section::SeeAlso => {
                let lines = self.consume_to_next_section();
                if dialect == Dialect::Numpy
                    && let Ok(items) = see_also_items(&lines)
                {
                    let has_output = !items.is_empty();
                    for rest in items {
                        sink.see_also(&rest);
                    }
                    has_output
                } else {
                    // The NumPy style creates an admonition from lines with no name, as the Google style always does.
                    sink.body(admonition_body(lines));
                    true
                }
            }
        }
    }
}

impl Sink<'_> {
    /// Adds the description of an item of `See Also` as one paragraph.
    /// Napoleon joins the lines of the description with a space (`' '.join(desc)`, `ext/napoleon/docstring.py`, line
    /// 1429).
    /// So the paragraph has no line end of the source, and no markup of the description ends at one.
    fn see_also(&mut self, rest: &[Line]) {
        let mut joined = Line::default();
        for (index, line) in rest.iter().enumerate() {
            if index > 0 {
                joined.text.push(' ');
                joined.cells.push(Cell { place: None, tab: Tab::None });
            }
            joined.text.push_str(&line.text);
            joined.cells.extend_from_slice(&line.cells);
        }
        let runs = inliner::parse(&Text::join(&[joined]), &self.memo.default_role);
        if runs.is_empty() {
            return;
        }
        self.memo.output.blocks.push(Block::of_runs(Scope::Paragraph, runs));
    }
}

/// Reports whether `line` is a comment of reStructuredText with a directive of Tersely.
fn is_tersely_directive(line: &Line) -> bool {
    lstrip(&line.text).strip_prefix(".. ").is_some_and(|comment| line_opening::opens_with_directive(lstrip(comment)))
}

/// Ports `_strip_empty` (`ext/napoleon/docstring.py`, line 1070).
/// `strip_empty` returns the lines without the empty lines at both ends.
fn strip_empty(mut lines: Vec<Line>) -> Vec<Line> {
    while lines.last().is_some_and(|line| line.text.is_empty()) {
        lines.pop();
    }
    let start = lines.iter().position(|line| !line.text.is_empty()).unwrap_or(lines.len());
    lines.split_off(start)
}

/// Ports the body that `_format_admonition` places after `.. note::`.
/// A body of one line stays on the line of the directive.
fn admonition_body(lines: Vec<Line>) -> Vec<Line> {
    let lines = strip_empty(lines);
    if lines.len() == 1 {
        return lines.iter().map(Line::strip).collect();
    }
    Doc::dedent(lines)
}

/// Returns `line` with `n` spaces before it.
/// No place of the source contains those spaces.
fn indent(line: &Line, n: usize) -> Line {
    let mut cells = vec![Cell { place: None, tab: Tab::None }; n];
    cells.extend_from_slice(&line.cells);
    Line { text: format!("{}{}", " ".repeat(n), line.text), cells, number: line.number }
}

/// Ports `_fix_field_desc` (`ext/napoleon/docstring.py`, line 609).
/// A list or a literal block that follows the colon of a field joins the paragraph of the field in the converted text.
/// So napoleon moves it.
/// The reader reads the description as a text of its own, so it retains the one change that the structure needs.
/// The block of a line that ends with `::` receives an indent of 4.
fn fix_field_desc(desc: Vec<Line>) -> Vec<Line> {
    if Doc::is_list(&desc) {
        return desc;
    }
    let Some(first) = desc.first() else {
        return desc;
    };
    if !first.text.ends_with("::") {
        return desc;
    }
    let indent_of_first = Doc::get_indent(&first.text);
    let block_indent = Doc::get_initial_indent(&desc[1..]);
    if block_indent > indent_of_first {
        return desc;
    }
    let mut indented_desc = vec![desc[0].clone()];
    indented_desc.extend(desc[1..].iter().map(|line| indent(line, 4)));
    indented_desc
}

/// This struct is the `ValueError` of `parse_item_name`.
/// It represents a line of `See Also` that contains no name of an item.
struct NotAnItemName;

/// Adds the item `name` with its description `rest`, as `push_item` of `_parse_numpydoc_see_also_section` does.
/// The name must match `_name_rgx`, which `parse_item_name` checks.
fn push_item(name: Option<&Line>, rest: &mut Vec<Line>, items: &mut Vec<Vec<Line>>) -> Result<(), NotAnItemName> {
    let Some(name) = name.filter(|name| !name.text.is_empty()) else {
        return Ok(());
    };
    if !NAME_RE.is_match(&name.text).unwrap_or(false) {
        return Err(NotAnItemName);
    }
    items.push(std::mem::take(rest));
    Ok(())
}

/// Ports `_parse_numpydoc_see_also_section` (`ext/napoleon/docstring.py`, line 1305).
/// It returns the description of each item, and an error where napoleon creates an admonition from the lines.
/// The names are markup, so the function retains only the lines after the colon of an item.
fn see_also_items(content: &[Line]) -> Result<Vec<Vec<Line>>, NotAnItemName> {
    let mut items: Vec<Vec<Line>> = Vec::new();
    let mut current_func: Option<Line> = None;
    let mut rest: Vec<Line> = Vec::new();
    for line in content {
        if is_blank(&line.text) {
            continue;
        }
        let name_end = NAME_RE.find(&line.text).ok().flatten().map(|name_match| name_match.end());
        if let Some(end) = name_end.filter(|&end| lstrip(&line.text[end..]).starts_with(':')) {
            push_item(current_func.as_ref(), &mut rest, &mut items)?;
            let after_name = line.slice_from(end);
            let colon_offset = after_name.text.find(':').unwrap_or(0);
            current_func = Some(line.slice(0, end));
            let first_line = after_name.slice_from(colon_offset + 1).strip();
            rest = if first_line.text.is_empty() { Vec::new() } else { vec![first_line] };
        } else if !line.text.starts_with(' ') {
            push_item(current_func.as_ref(), &mut rest, &mut items)?;
            current_func = None;
            if line.text.contains(',') {
                let mut start = 0;
                for part in line.text.split(',') {
                    let piece = line.slice(start, start + part.len());
                    start += part.len() + 1;
                    if !is_blank(&piece.text) {
                        push_item(Some(&piece), &mut Vec::new(), &mut items)?;
                    }
                }
            } else if !is_blank(&line.text) {
                current_func = Some(line.clone());
            }
        } else if current_func.is_some() {
            rest.push(line.strip());
        }
    }
    push_item(current_func.as_ref(), &mut rest, &mut items)?;
    Ok(items)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &str) -> Vec<Line> {
        text.split('\n')
            .enumerate()
            .map(|(i, line)| {
                Line::source(line, u32::try_from(i + 1).unwrap_or(1), crate::text::position::ByteInLine::ZERO)
            })
            .collect()
    }

    fn texts(lines: &[Line]) -> Vec<&str> {
        lines.iter().map(|line| line.text.as_str()).collect()
    }

    #[test]
    fn a_field_is_split_at_the_first_colon_that_no_role_hides() {
        let partition = Doc::partition_field_on_colon(&lines("name (int): the :class:`a:b` thing")[0]);
        assert_eq!(
            (partition.before.text.as_str(), partition.colon_offset, partition.after.text.as_str()),
            ("name (int)", Some(10), "the :class:`a:b` thing")
        );
        let partition = Doc::partition_field_on_colon(&lines(":class:`a:b` only")[0]);
        assert_eq!((partition.before.text.as_str(), partition.colon_offset), (":class:`a:b` only", None));
        let partition = Doc::partition_field_on_colon(&lines("a::b: c")[0]);
        assert_eq!((partition.before.text.as_str(), partition.colon_offset), ("a::b", Some(4)));
    }

    // Python's `\S` is the complement of its `\s`, which contains `\x1c` to `\x1f`.
    #[test]
    fn a_directive_line_has_a_name_without_python_whitespace() {
        assert!(DIRECTIVE_RE.is_match(".. note::").unwrap_or(false));
        assert!(!DIRECTIVE_RE.is_match(".. \u{1c}::").unwrap_or(true));
        assert!(!DIRECTIVE_RE.is_match(".. a\u{1f}b::").unwrap_or(true));
    }

    #[test]
    fn dedent_removes_the_least_indent_from_each_line() {
        assert_eq!(texts(&Doc::dedent(lines("  a\n    b\n\n  c"))), ["a", "  b", "", "c"]);
    }

    #[test]
    fn a_see_also_item_has_a_name_and_a_description_after_its_colon() {
        let items = see_also_items(&lines("func_a : Does a.\n    more a\nfunc_b, func_c\n"))
            .map(|items| items.iter().map(|rest| texts(rest).join("|")).collect::<Vec<_>>());
        assert_eq!(items.ok(), Some(vec!["Does a.|more a".to_string(), String::new(), String::new()]));
        // `_name_rgx` matches a prefix, so a line that opens with a word has a name.
        // Only a line like `!! x` has no name.
        assert!(see_also_items(&lines("!! x")).is_err());
    }
}
