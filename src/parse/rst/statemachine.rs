// SPDX-License-Identifier: MIT
//! This module ports the line handling and the state machine of `docutils/statemachine.py`.
//!
//! It tracks the lines of the input, the current line, and the search of a transition that matches it.
//! The states themselves, which `parsers/rst/states.py` defines, live in `states.rs`.
//! A line carries the place of each of its bytes, so the blocks that the states produce retain their source places.

use fancy_regex::{Captures, Regex};

use super::directives::TextOption;
use super::states::{FieldMode, Memo, Opener, Out, State, Tr};
use crate::parse::ir::blocks::Run;
use crate::parse::ir::map::Scope;
use crate::parse::pytext::{Line, byte_of_char, char_len, is_blank, lstrip};

/// This is a list of lines, which ports the part of `StringList` and `ViewList` that the parser calls.
/// A slice of the Python list writes back to its parent, and no caller of the parser relies on that.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct StringList {
    pub(super) data: Vec<Line>,
}

impl StringList {
    pub(crate) fn new(data: Vec<Line>) -> Self {
        Self { data }
    }

    pub(super) fn len(&self) -> usize {
        self.data.len()
    }

    pub(super) fn is_empty(&self) -> bool {
        self.data.is_empty()
    }

    /// Returns the lines from `start` to `stop`, as `self[start:stop]` does.
    pub(super) fn slice(&self, start: usize, stop: usize) -> Self {
        let stop = stop.min(self.data.len());
        let start = start.min(stop);
        Self { data: self.data[start..stop].to_vec() }
    }

    pub(super) fn slice_from(&self, start: usize) -> Self {
        self.slice(start, self.data.len())
    }

    /// Ports `ViewList.trim_start` (`statemachine.py`, line 1252).
    pub(super) fn trim_start(&mut self, n: usize) {
        self.data.drain(..n.min(self.data.len()));
    }

    /// Ports `ViewList.trim_end` (`statemachine.py`, line 1266).
    pub(super) fn trim_end(&mut self, n: usize) {
        let retained = self.data.len().saturating_sub(n);
        self.data.truncate(retained);
    }

    /// Ports `StringList.trim_left`.
    /// It removes `length` characters from each line from `start` to `end`.
    pub(super) fn trim_left(&mut self, length: usize, start: usize, end: usize) {
        let end = end.min(self.data.len());
        for line in self.data.iter_mut().take(end).skip(start) {
            *line = line.drop_chars(length);
        }
    }

    /// Ports `StringList.get_text_block` (`statemachine.py`, line 1345).
    /// The error contains the lines before the first line that starts with a space, which `UnexpectedIndentationError`
    /// contains.
    pub(super) fn get_text_block(&self, start: usize, flush_left: bool) -> Result<Self, Self> {
        let mut end = start;
        while end < self.data.len() {
            let line = &self.data[end];
            if is_blank(&line.text) {
                break;
            }
            if flush_left && line.text.starts_with(' ') {
                return Err(self.slice(start, end));
            }
            end += 1;
        }
        Ok(self.slice(start, end))
    }

    /// Ports `StringList.get_indented` (`statemachine.py`, line 1366).
    /// Only a space opens an indented line: the test is `line[0] != ' '` (`statemachine.py`, line 1397).
    /// A tab or another whitespace character does not open an indented line, and the original does the same.
    /// The indents count characters, so a no-break space after the spaces counts as one, as `len(line) - len(stripped)`
    /// does.
    /// It returns the block, its indent in characters, and whether a blank line or the end of the input ends it.
    pub(super) fn get_indented(
        &self,
        start: usize,
        until_blank: bool,
        strip_indent: bool,
        block_indent: Option<usize>,
        first_indent: Option<usize>,
    ) -> (Self, usize, bool) {
        let mut indent = block_indent;
        let mut end = start;
        let first_indent = if block_indent.is_some() && first_indent.is_none() { block_indent } else { first_indent };
        if first_indent.is_some() {
            end += 1;
        }
        let last = self.data.len();
        let mut blank_finish = true;
        while end < last {
            let line = &self.data[end].text;
            let outside = !line.is_empty()
                && (!line.starts_with(' ')
                    || block_indent.is_some_and(|width| !is_blank(&line[..byte_of_char(line, width)])));
            if outside {
                blank_finish = end > start && is_blank(&self.data[end - 1].text);
                break;
            }
            let stripped = lstrip(line);
            if stripped.is_empty() {
                if until_blank {
                    blank_finish = true;
                    break;
                }
            } else if block_indent.is_none() {
                let line_indent = char_len(line) - char_len(stripped);
                indent = Some(indent.map_or(line_indent, |known| known.min(line_indent)));
            }
            end += 1;
        }
        let mut block = self.slice(start, end);
        if let Some(width) = first_indent
            && let Some(first) = block.data.first_mut()
        {
            *first = first.drop_chars(width);
        }
        let indent = indent.unwrap_or(0);
        if indent > 0 && strip_indent {
            let from = usize::from(first_indent.is_some());
            let end = block.len();
            block.trim_left(indent, from, end);
        }
        (block, indent, blank_finish)
    }
}

/// This enum is what a transition method raises in docutils: the end of the input, or a correction of the machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Flow {
    /// This variant represents `EOFError`.
    Eof,
    /// This variant represents `TransitionCorrection`.
    /// The machine steps back one line and tries the transition `Tr` only.
    Transition(Tr),
    /// This variant represents `StateCorrection`.
    /// The machine steps back one line, enters the state, and tries the transition if there is one.
    State(State, Option<Tr>),
}

/// This is the result of a method that can raise.
pub(super) type R<T> = Result<T, Flow>;

/// This is what a nested parse reports to its caller.
#[derive(Clone, Copy, Debug)]
pub(super) struct Nested {
    /// This is the absolute offset of the last line that the nested machine read.
    #[expect(dead_code, reason = "`nested_parse` of docutils returns it, and no caller of the port reads it")]
    pub(super) offset: i64,
    /// This is the block of the first child of the parsed node, when that child is a paragraph.
    pub(super) first_paragraph: Option<usize>,
    /// This is the block of the caption of a figure: the first child after the targets and the pending nodes.
    pub(super) caption: Option<usize>,
}

impl Nested {
    /// Returns what a nested parse reports where the reader read none, because the nesting is too deep.
    /// The parse stopped at the last line of `block`.
    pub(super) fn skipped(block: &StringList, input_offset: i64) -> Self {
        let lines = i64::try_from(block.len()).unwrap_or(i64::MAX);
        Self { offset: input_offset.saturating_add(lines).saturating_sub(1), first_paragraph: None, caption: None }
    }
}

/// This enum is what a state of the machine knows of the node that it fills.
/// The parser retains no node, and only these facts of the parent decide what a state does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Node {
    /// This variant represents the document or a section of it, whose depth the field `depth` of the machine stores.
    Section,
    BulletList(char),
    EnumeratedList(&'static str),
    /// This variant stores the first name of a substitution definition.
    Substitution(String),
    /// This variant represents the content of a directive that Sphinx parses with titles.
    /// That content is in a container that no section contains.
    Titled,
    Other,
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "the machine retains the flags of the states that `states.py` defines"
)]
/// This struct is a state machine of docutils with its states.
/// It is `StateMachineWS` with `RSTStateMachine`, `NestedStateMachine` and the data of each state.
/// The states of `states.py` store an attribute each, and a machine never uses two states of one kind.
pub(crate) struct Machine<'m> {
    pub(super) memo: &'m mut Memo,
    pub(super) input_lines: StringList,
    pub(super) input_offset: i64,
    pub(super) line_offset: i64,
    pub(super) line: Option<Line>,
    pub(super) current_state: State,
    pub(crate) match_titles: bool,
    /// This is the scope of the blocks that the machine produces, unless a construct of its own produces another.
    pub(super) scope: Scope,
    pub(crate) node: Node,
    /// This is the depth of the section that the machine fills.
    /// Only the machine of the document and the machine of a content with titles change it.
    pub(crate) depth: usize,
    /// This is `blank_finish` of the state that `nested_list_parse` reads back.
    pub(super) blank_finish: bool,
    /// These fields store the attributes `lastordinal`, `format` and `auto` of `EnumeratedList`.
    pub(super) lastordinal: Option<i128>,
    pub(super) format: &'static str,
    pub(super) auto: bool,
    /// These fields store the facts of `QuotedLiteralBlock`: the character that starts each line of the block, and the
    /// line that opened the block.
    pub(super) quote: Option<char>,
    pub(super) initial_lineno: i64,
    /// These are the runs of each line of a line block, which the machine of a line block fills.
    pub(super) line_runs: Vec<Vec<Run>>,
    pub(crate) field_mode: FieldMode,
    /// These are the text options of the directive whose options the machine reads, each with its scope.
    pub(super) options: &'static [TextOption],
    /// This is the value of each option that the machine read, in order.
    pub(super) option_values: Vec<(String, String)>,
    /// These fields count the nodes that the machine has created.
    /// They also store the blocks of the first and the last node, when that node is a paragraph.
    pub(super) children: usize,
    pub(super) first_paragraph: Option<usize>,
    pub(super) last_paragraph: Option<usize>,
    /// These fields store the first child that `Figure.run` selects as the caption, and whether the machine has seen a
    /// child of that kind.
    pub(super) caption: Option<usize>,
    pub(super) caption_seen: bool,
    /// This is the line that the last transition matched, which opens the level that a nested parse of it creates.
    pub(super) opener: Opener,
}

impl<'m> Machine<'m> {
    pub(crate) fn new(memo: &'m mut Memo, initial_state: State) -> Self {
        Self {
            memo,
            input_lines: StringList::default(),
            input_offset: 0,
            line_offset: -1,
            line: None,
            current_state: initial_state,
            match_titles: false,
            scope: Scope::Paragraph,
            node: Node::Other,
            depth: 0,
            blank_finish: true,
            lastordinal: None,
            format: "",
            auto: false,
            quote: None,
            initial_lineno: 0,
            line_runs: Vec::new(),
            field_mode: FieldMode::Plain,
            options: &[],
            option_values: Vec::new(),
            children: 0,
            first_paragraph: None,
            last_paragraph: None,
            caption: None,
            caption_seen: false,
            opener: Opener::default(),
        }
    }

    pub(super) fn line_at(&self, offset: i64) -> Option<&Line> {
        usize::try_from(offset).ok().and_then(|at| self.input_lines.data.get(at))
    }

    /// Ports `StateMachine.run` (`statemachine.py`, line 181).
    /// The machine reads the lines of `input_lines` from the first one, and it stops at the end of the lines.
    /// An `EOFError` of a transition causes the state to read its `eof`.
    /// A correction that a method raises causes the machine to step back one line and try again, as `StateMachine.run`
    /// of `statemachine.py` does.
    /// A correction that the `eof` method raises ends the same way.
    /// The reason is that `eof` runs inside the `except` clause that the outer `try` of the original encloses.
    pub(crate) fn run(&mut self, input_lines: StringList, input_offset: i64) {
        self.input_lines = input_lines;
        self.input_offset = input_offset;
        self.line_offset = -1;
        let mut transitions: Option<Tr> = None;
        let mut context: Vec<Line> = Self::bof();
        let mut state = self.current_state;
        loop {
            let step = self.next_line(1).and_then(|()| self.check_line(&mut context, state, transitions));
            let step = match step {
                Err(Flow::Eof) => match self.eof(state, &mut context) {
                    Ok(()) | Err(Flow::Eof) => break,
                    Err(flow) => Err(flow),
                },
                other => other,
            };
            let next_state = match step {
                Err(Flow::Transition(name)) => {
                    self.previous_line(1);
                    transitions = Some(name);
                    continue;
                }
                Err(Flow::State(next, name)) => {
                    self.previous_line(1);
                    transitions = name;
                    Some(next)
                }
                // `EOFError` cannot reach here, because the match above handled it.
                Err(Flow::Eof) => break,
                Ok(next) => {
                    transitions = None;
                    next
                }
            };
            if let Some(next) = next_state {
                self.current_state = next;
            }
            state = self.current_state;
        }
    }

    /// Sets the kind of field list that a nested list machine reads, when the caller names one.
    pub(super) fn override_field_mode(&mut self, field_mode: Option<FieldMode>) {
        if let Some(field_mode) = field_mode {
            self.field_mode = field_mode;
        }
    }

    /// Ports `StateMachine.next_line` (`statemachine.py`, line 295).
    pub(super) fn next_line(&mut self, n: i64) -> R<()> {
        self.line_offset += n;
        self.line = self.line_at(self.line_offset).cloned();
        if self.line.is_none() { Err(Flow::Eof) } else { Ok(()) }
    }

    /// Ports `StateMachine.is_next_line_blank` (`statemachine.py`, line 308).
    pub(super) fn is_next_line_blank(&self) -> bool {
        self.line_at(self.line_offset + 1).is_none_or(|line| is_blank(&line.text))
    }

    /// Ports `StateMachine.at_eof` (`statemachine.py`, line 315).
    pub(super) fn at_eof(&self) -> bool {
        self.line_offset >= i64::try_from(self.input_lines.len()).unwrap_or(i64::MAX) - 1
    }

    /// Ports `StateMachine.previous_line` (`statemachine.py`, line 323).
    pub(super) fn previous_line(&mut self, n: i64) {
        self.line_offset -= n;
        self.line = if self.line_offset < 0 { None } else { self.line_at(self.line_offset).cloned() };
    }

    /// Ports `StateMachine.goto_line` (`statemachine.py`, line 333), which `RSTState.goto_line` calls and whose
    /// `EOFError` it swallows.
    pub(super) fn goto_line(&mut self, line_offset: i64) {
        self.line_offset = line_offset - self.input_offset;
        self.line = self.line_at(self.line_offset).cloned();
    }

    /// Ports `StateMachine.abs_line_offset` (`statemachine.py`, line 350).
    pub(super) fn abs_line_offset(&self) -> i64 {
        self.line_offset + self.input_offset
    }

    /// Ports `StateMachine.abs_line_number` (`statemachine.py`, line 354).
    pub(super) fn abs_line_number(&self) -> i64 {
        self.line_offset + self.input_offset + 1
    }

    /// Returns the current line, which a transition method can rely on to exist.
    pub(super) fn current(&self) -> Line {
        self.line.clone().unwrap_or_default()
    }

    /// Returns the lines from the one after the current line to the end, which `input_lines[offset:]` produces.
    pub(super) fn rest_lines(&self) -> StringList {
        self.input_lines.slice_from(usize::try_from(self.line_offset + 1).unwrap_or(0))
    }

    /// Ports `StateMachine.get_text_block` (`statemachine.py`, line 395).
    /// It returns the block, and whether `UnexpectedIndentationError` stopped it.
    #[expect(clippy::let_underscore_must_use, reason = "the line that next_line reaches is in the block, so it exists")]
    pub(super) fn get_text_block(&mut self, flush_left: bool) -> (StringList, bool) {
        let start = usize::try_from(self.line_offset).unwrap_or(0);
        let (block, unexpected) = match self.input_lines.get_text_block(start, flush_left) {
            Ok(block) => (block, false),
            Err(block) => (block, true),
        };
        let step = i64::try_from(block.len()).unwrap_or(0) - 1;
        // The block is at least the current line, so the line that `next_line` reaches exists.
        let _ = self.next_line(step);
        (block, unexpected)
    }

    /// Ports `StateMachine.check_line` (`statemachine.py`, line 413).
    fn check_line(&mut self, context: &mut Vec<Line>, state: State, transitions: Option<Tr>) -> R<Out> {
        let line = self.current();
        let names: Vec<Tr> = match transitions {
            Some(name) => vec![name],
            None => state.transition_order(self.quote),
        };
        for name in names {
            let pattern = State::pattern(name, self.quote);
            let Ok(Some(caps)) = pattern.captures(line.text.as_str()) else {
                continue;
            };
            let found = Match { line: &line, caps };
            return self.transition(state, name, &found, context);
        }
        Ok(None)
    }

    /// Ports `StateMachineWS.get_indented` (`statemachine.py`, line 789).
    /// It returns the block, its indent, the absolute offset of its first line, and `blank_finish`.
    #[expect(clippy::let_underscore_must_use, reason = "the line that next_line reaches is in the block, so it exists")]
    pub(super) fn get_indented(&mut self, until_blank: bool, strip_indent: bool) -> (StringList, usize, i64, bool) {
        let mut offset = self.abs_line_offset();
        let start = usize::try_from(self.line_offset).unwrap_or(0);
        let (mut indented, indent, blank_finish) =
            self.input_lines.get_indented(start, until_blank, strip_indent, None, None);
        if !indented.is_empty() {
            let _ = self.next_line(i64::try_from(indented.len()).unwrap_or(1) - 1);
        }
        while indented.data.first().is_some_and(|line| is_blank(&line.text)) {
            indented.trim_start(1);
            offset += 1;
        }
        (indented, indent, offset, blank_finish)
    }

    /// Ports `StateMachineWS.get_known_indented` (`statemachine.py`, line 815).
    #[expect(clippy::let_underscore_must_use, reason = "the line that next_line reaches is in the block, so it exists")]
    pub(super) fn get_known_indented(
        &mut self,
        indent: usize,
        until_blank: bool,
        strip_indent: bool,
    ) -> (StringList, i64, bool) {
        let mut offset = self.abs_line_offset();
        let start = usize::try_from(self.line_offset).unwrap_or(0);
        let (mut indented, _, blank_finish) =
            self.input_lines.get_indented(start, until_blank, strip_indent, Some(indent), None);
        let _ = self.next_line(i64::try_from(indented.len()).unwrap_or(1) - 1);
        while indented.data.first().is_some_and(|line| is_blank(&line.text)) {
            indented.trim_start(1);
            offset += 1;
        }
        (indented, offset, blank_finish)
    }

    /// Ports `StateMachineWS.get_first_known_indented` (`statemachine.py`, line 845).
    #[expect(clippy::let_underscore_must_use, reason = "the line that next_line reaches is in the block, so it exists")]
    pub(super) fn get_first_known_indented(
        &mut self,
        indent: usize,
        until_blank: bool,
        strip_indent: bool,
        strip_top: bool,
    ) -> (StringList, usize, i64, bool) {
        let mut offset = self.abs_line_offset();
        let start = usize::try_from(self.line_offset).unwrap_or(0);
        let (mut indented, indent, blank_finish) =
            self.input_lines.get_indented(start, until_blank, strip_indent, None, Some(indent));
        let _ = self.next_line(i64::try_from(indented.len()).unwrap_or(1) - 1);
        if strip_top {
            while indented.data.first().is_some_and(|line| is_blank(&line.text)) {
                indented.trim_start(1);
                offset += 1;
            }
        }
        (indented, indent, offset, blank_finish)
    }
}

/// This is the match of a transition: the line, and the groups of its pattern.
pub(super) struct Match<'t> {
    pub(super) line: &'t Line,
    pub(super) caps: Captures<'t, str>,
}

impl Match<'_> {
    /// Returns the end of the match, which `match.end()` returns.
    pub(super) fn end(&self) -> usize {
        self.caps.get(0).map_or(0, |found| found.end())
    }

    /// Returns the text of group `index`, which `match.group(index)` returns, or `None` when it did not participate.
    pub(super) fn group(&self, index: usize) -> Option<&str> {
        self.caps.get(index).map(|found| found.as_str())
    }

    pub(super) fn named(&self, name: &str) -> Option<&str> {
        self.caps.name(name).map(|found| found.as_str())
    }

    /// Returns the text of the whole match, which `match.group()` returns.
    pub(super) fn whole(&self) -> &str {
        self.group(0).unwrap_or("")
    }
}

/// Compiles the pattern `pattern`, which a transition tries at the start of a line as `re.match` does.
#[expect(clippy::expect_used, reason = "compiled once from a static literal pattern")]
pub(super) fn anchored(pattern: &str) -> Regex {
    Regex::new(&format!(r"\A(?:{pattern})")).expect("valid static fancy-regex")
}

/// Compiles the pattern `pattern` of a search, as `re.search` does.
#[expect(clippy::expect_used, reason = "compiled once from a static literal pattern")]
pub(super) fn searching(pattern: &str) -> Regex {
    Regex::new(pattern).expect("valid static fancy-regex")
}
