// SPDX-License-Identifier: MIT
//! This module ports the states of the body parser of `docutils/parsers/rst/states.py` (docutils 0.23.1).
//!
//! A state decides what a line is, and the machine of `statemachine.rs` calls the transition that matches it.
//! docutils builds nodes.
//! The reader produces the blocks of prose that the nodes contain, in the order of the source.
//! Each paragraph, title, attribution and caption becomes a block with the kinds of its bytes.
//! The parts that contain no prose, such as a literal block, a table, a comment or a target, produce no block.
//! The reader retains what decides a block: where a construct starts, where it ends, and what its parent is.
//! The system messages that docutils produces for a malformed construct are not part of the port, because they contain
//! no text of the source.
//! The constructs that docutils drops as errors retain the kinds that a valid one has.

#![expect(
    clippy::unnecessary_wraps,
    reason = "each transition method has the signature that `Machine::transition` calls, and some of them raise a correction or the end of the lines"
)]

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::sync::{Arc, LazyLock};

use fancy_regex::Regex;

use super::directives::{OptionSyntax, TextOption};
use super::inliner::{self, Text};
use super::roles::DefaultRole;
use super::roman_numerals;
use super::statemachine::{Flow, Machine, Match, Nested, Node, R, StringList, anchored};
use super::unicode::column_width;
use crate::parse::ir::blocks::{Block, BlockLead, BlockList, ListMarker, ReaderOutput, Run, Skip};
use crate::parse::ir::map::{Place, Scope};
use crate::parse::pytext::{Line, char_len, is_blank, lstrip, rstrip, strip};
use crate::text::position::LineNumber;

/// The reader counts directives, block quotes, lists and the other constructs that contain a body for this limit.
/// Each level is a nested parse of a body, so the stack of the process contains no more than this many levels.
pub(crate) use crate::parse::nesting::MAX_LEVELS;

/// This is the line of a construct that opens a level of nesting, and the place of its first character.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Opener {
    pub(crate) line_number: u32,
    pub(crate) place: Option<Place>,
}

impl Opener {
    /// Returns the opener that `line` contains: the place of its first character that is not whitespace.
    pub(crate) fn of(line: &Line) -> Self {
        let place = line
            .text
            .char_indices()
            .find(|&(_, ch)| !crate::parse::pytext::is_space(ch))
            .and_then(|(offset, _)| line.cells.get(offset).and_then(|cell| cell.place));
        Self { line_number: line.number, place }
    }
}

/// This enum selects whether the first field list of the input is bibliographic metadata.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MetadataMode {
    Enabled,
    Disabled,
}

/// This is what the memo of `RSTStateMachine` in `states.py` contains, and what the machines of one parse share.
pub(crate) struct Memo {
    pub(crate) output: ReaderOutput,
    /// These are the styles of the section titles, in the order in which they appeared: `memo.title_styles`.
    /// A style is the overline character, when there is one, and the underline character.
    pub(super) title_styles: Vec<(Option<char>, char)>,
    /// These are the lists that are open, innermost last.
    pub(super) lists: Vec<BlockList>,
    /// This indicates whether the first field list of the file is still metadata.
    /// It is metadata when only nodes of `PreBibliographic`, such as comments and targets, appeared before it.
    pub(super) allows_metadata: bool,
    /// This is the number of levels of nesting that are open.
    level: usize,
    /// This is the opener of the first level past `MAX_LEVELS`, when a parse reached one.
    pub(crate) nesting_overflow: Option<Opener>,
    /// This is the marker before the text of a list item on its line.
    /// It includes the markers of the items that open on the same line.
    list_marker_by_line: BTreeMap<LineNumber, ListMarker>,
    /// This is what text in one pair of backquotes with no role is.
    /// The docstring reader sets it for the `numpy` style, and the configuration of the project can declare a role.
    pub(crate) default_role: DefaultRole,
}

impl Memo {
    pub(crate) fn new(metadata_mode: MetadataMode) -> Self {
        Self {
            output: ReaderOutput::default(),
            title_styles: Vec::new(),
            lists: Vec::new(),
            allows_metadata: metadata_mode == MetadataMode::Enabled,
            level: 0,
            nesting_overflow: None,
            list_marker_by_line: BTreeMap::new(),
            default_role: DefaultRole::default(),
        }
    }

    /// Records the marker of a list item, the part of `line` before the byte `end`.
    fn note_list_marker(&mut self, line: &Line, end: usize) {
        let place_at = |index: usize| line.cells.get(index).and_then(|cell| cell.place);
        let (Some(start), Some(content)) = (place_at(0), place_at(end)) else {
            return;
        };
        let marker = match self.list_marker_by_line.remove(&start.line) {
            Some(outer) if outer.end == start.offset => ListMarker { end: content.offset, ..outer },
            _ => ListMarker { start, end: content.offset },
        };
        self.list_marker_by_line.insert(start.line, marker);
    }

    /// Opens a level of nesting, and returns whether the level is within `MAX_LEVELS`.
    /// A level past the limit opens nothing, and the first such level records its opener in `nesting_overflow`.
    pub(crate) fn descend(&mut self, opener: Opener) -> bool {
        if self.level >= MAX_LEVELS {
            self.nesting_overflow.get_or_insert(opener);
            return false;
        }
        self.level += 1;
        true
    }

    /// Closes the level that `descend` opened.
    pub(crate) fn ascend(&mut self) {
        self.level = self.level.saturating_sub(1);
    }
}

/// This is the output of a transition: the state to enter, where `None` retains the current one.
pub(super) type Out = Option<State>;

/// These are the states of the machine, which are the classes of `states.py` that the body parser uses.
/// The states for RFC 2822 headers are not part of the port: no state of the body parser reaches them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum State {
    Body,
    BulletList,
    DefinitionList,
    EnumeratedList,
    FieldList,
    OptionList,
    LineBlock,
    ExtensionOptions,
    Explicit,
    Text,
    Definition,
    Line,
    SubstitutionDef,
    QuotedLiteralBlock,
}

/// These are the names of the transitions, which are the keys of the `patterns` of the states.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Tr {
    Blank,
    Indent,
    Bullet,
    Enumerator,
    FieldMarker,
    OptionMarker,
    Doctest,
    LineBlock,
    GridTableTop,
    SimpleTableTop,
    ExplicitMarkup,
    Anonymous,
    Line,
    Text,
    Underline,
    EmbeddedDirective,
    InitialQuoted,
    Quoted,
}

/// This is the kind of the field lists that a machine reads, which decides what a field body is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FieldMode {
    /// Every body is prose.
    Plain,
    /// These are the fields of the Python domain: the body of a field that contains a type is not prose.
    Info,
    /// These are the fields of a function of the domain `c`.
    InfoC,
    /// These are the fields of a function, a method or a class of the domain `js`.
    InfoJs,
    /// This is the first field list of a file, whose fields contain metadata.
    /// A name, a date or a version is not a sentence.
    Metadata,
}

/// This is the `Body.patterns` and the other patterns that the states use.
pub(super) struct Patterns {
    blank: Regex,
    indent: Regex,
    bullet: Regex,
    enumerator: Regex,
    pub(super) field_marker: Regex,
    option_marker: Regex,
    doctest: Regex,
    line_block: Regex,
    grid_table_top: Regex,
    simple_table_top: Regex,
    explicit_markup: Regex,
    anonymous: Regex,
    line: Regex,
    text: Regex,
    embedded_directive: Regex,
    initial_quoted: Regex,
    /// This is `Body.grid_table_top_pat`, which also matches the bottom of a table.
    pub(super) grid_table_top_pat: Regex,
    /// This is `Body.simple_table_border_pat`.
    pub(super) simple_table_border_pat: Regex,
    /// This is `Body.attribution_pattern`.
    attribution: Regex,
    /// This is `Text.classifier_delimiter`.
    #[expect(
        dead_code,
        reason = "the port retains each pattern of `Text`, and the reader does not split the classifiers of a term"
    )]
    pub(super) classifier_delimiter: Regex,
}

/// Each entry is the name of an enumerated list sequence.
pub(super) const SEQUENCES: [&str; 5] = ["arabic", "loweralpha", "upperalpha", "lowerroman", "upperroman"];

/// This is `Inliner.simplename`, which matches the simple reference names of the inliner.
/// Here `\w` means the characters of `str.isalnum`.
pub(super) const SIMPLENAME: &str = r"(?:(?!_)[\p{L}\p{N}_])+(?:[-._+:](?:(?!_)[\p{L}\p{N}_])+)*";

pub(super) static PATTERNS: LazyLock<Patterns> = LazyLock::new(|| {
    // These patterns are `Body.pats` of `states.py`.
    let nonalphanum7bit = r"[!-/:-@\[-`{-~]";
    let alphanum = "[a-zA-Z0-9]";
    let alphanumplus = "[a-zA-Z0-9_-]";
    let alpha = "[a-zA-Z]";
    let enum_ = "([0-9]+|[a-z]|[A-Z]|[ivxlcdm]+|[IVXLCDM]+|#)";
    let optname = format!("{alphanum}{alphanumplus}*");
    let optarg = format!("({alpha}{alphanumplus}*|<[^<>]+>)");
    let shortopt = format!("(-|\\+){alphanum}( ?{optarg})?");
    let longopt = format!("(--|/){optname}([ =]{optarg})?");
    let option = format!("({shortopt}|{longopt})");
    let parens = format!(r"(?P<parens>\({enum_}\))");
    let rparen = format!(r"(?P<rparen>{enum_}\))");
    let period = format!(r"(?P<period>{enum_}\.)");
    Patterns {
        blank: anchored(" *$"),
        indent: anchored(" +"),
        bullet: anchored("[-+*\u{2022}\u{2023}\u{2043}]( +|$)"),
        enumerator: anchored(&format!("({parens}|{rparen}|{period})( +|$)")),
        field_marker: anchored(r":(?![: ])([^:\\]|\\.|:(?!([ `]|$)))*(?<! ):( +|$)"),
        option_marker: anchored(&format!("{option}(, {option})*(  +| ?$)")),
        doctest: anchored(">>>( +|$)"),
        line_block: anchored(r"\|( +|$)"),
        grid_table_top: anchored(r"\+-[-+]+-\+ *$"),
        simple_table_top: anchored("=+( +=+)+ *$"),
        explicit_markup: anchored(r"\.\.( +|$)"),
        anonymous: anchored("__( +|$)"),
        line: anchored(&format!(r"({nonalphanum7bit})\1* *$")),
        text: anchored(""),
        embedded_directive: anchored(&format!("({SIMPLENAME})::( +|$)")),
        initial_quoted: anchored(&format!("({nonalphanum7bit})")),
        grid_table_top_pat: anchored(r"\+-[-+]+-\+ *$"),
        simple_table_border_pat: anchored("=+[ =]*$"),
        attribution: anchored("(---?(?!-)|\u{2014}) *(?=[^ \\n])"),
        classifier_delimiter: super::statemachine::searching(" +: +"),
    }
});

impl State {
    /// Reports whether the state is `Body` or one of the states that `SpecializedBody` derives from it.
    fn is_body(self) -> bool {
        matches!(
            self,
            Self::Body
                | Self::BulletList
                | Self::DefinitionList
                | Self::EnumeratedList
                | Self::FieldList
                | Self::OptionList
                | Self::LineBlock
                | Self::ExtensionOptions
                | Self::Explicit
        )
    }

    /// Returns the transitions of the state in the order that `check_line` tries them.
    /// The two transitions of `StateWS` appear first, and then `initial_transitions` of the class.
    /// `QuotedLiteralBlock` swaps its `initial_quoted` transition for `quoted` once it has read the character that
    /// starts the first line.
    pub(super) fn transition_order(self, quote: Option<char>) -> Vec<Tr> {
        match self {
            _ if self.is_body() => vec![
                Tr::Blank,
                Tr::Indent,
                Tr::Bullet,
                Tr::Enumerator,
                Tr::FieldMarker,
                Tr::OptionMarker,
                Tr::Doctest,
                Tr::LineBlock,
                Tr::GridTableTop,
                Tr::SimpleTableTop,
                Tr::ExplicitMarkup,
                Tr::Anonymous,
                Tr::Line,
                Tr::Text,
            ],
            Self::SubstitutionDef => vec![Tr::Blank, Tr::Indent, Tr::EmbeddedDirective, Tr::Text],
            Self::Text | Self::Definition | Self::Line => vec![Tr::Blank, Tr::Indent, Tr::Underline, Tr::Text],
            Self::Body
            | Self::BulletList
            | Self::DefinitionList
            | Self::EnumeratedList
            | Self::FieldList
            | Self::OptionList
            | Self::LineBlock
            | Self::ExtensionOptions
            | Self::Explicit
            | Self::QuotedLiteralBlock => match quote {
                // `State.add_transition` puts the new transition in front of the others.
                Some(_) => vec![Tr::Quoted, Tr::Blank, Tr::Indent, Tr::Text],
                None => vec![Tr::Blank, Tr::Indent, Tr::InitialQuoted, Tr::Text],
            },
        }
    }

    pub(super) fn pattern(tr: Tr, quote: Option<char>) -> Cow<'static, Regex> {
        let p: &'static Patterns = &PATTERNS;
        Cow::Borrowed(match tr {
            Tr::Blank => &p.blank,
            Tr::Indent => &p.indent,
            Tr::Bullet => &p.bullet,
            Tr::Enumerator => &p.enumerator,
            Tr::FieldMarker => &p.field_marker,
            Tr::OptionMarker => &p.option_marker,
            Tr::Doctest => &p.doctest,
            Tr::LineBlock => &p.line_block,
            Tr::GridTableTop => &p.grid_table_top,
            Tr::SimpleTableTop => &p.simple_table_top,
            Tr::ExplicitMarkup => &p.explicit_markup,
            Tr::Anonymous => &p.anonymous,
            // `Text.patterns['underline']` is `Body.patterns['line']`.
            Tr::Line | Tr::Underline => &p.line,
            Tr::Text => &p.text,
            Tr::EmbeddedDirective => &p.embedded_directive,
            Tr::InitialQuoted => &p.initial_quoted,
            Tr::Quoted => {
                let quote = quote.map(String::from).unwrap_or_default();
                return Cow::Owned(anchored(&fancy_regex::escape(&quote)));
            }
        })
    }

    /// Returns the state that a transition names for the next line.
    /// `make_transition` assigns a transition the state of its own class, unless `initial_transitions` names another.
    fn next_state(self, tr: Tr) -> State {
        match (self, tr) {
            // `Text.initial_transitions` is `[('underline', 'Body'), ('text', 'Body')]`.
            (Self::Text | Self::Definition | Self::Line, Tr::Underline | Tr::Text) => Self::Body,
            _ => self,
        }
    }
}

/// Returns the scope of a block inside a construct of scope `own`: the scope of the outermost item or block quote wins.
pub(super) fn nested_scope(outer: Scope, own: Scope) -> Scope {
    if outer == Scope::Paragraph { own } else { outer }
}

impl Machine<'_> {
    /// Dispatches the transition `tr` of `state`, which `check_line` found, to the method of the state.
    /// Each arm is the method of the class that `states.py` names in its comment.
    pub(super) fn transition(&mut self, state: State, tr: Tr, m: &Match<'_>, context: &mut Vec<Line>) -> R<Out> {
        self.opener = Opener::of(m.line);
        let next = state.next_state(tr);
        match (state, tr) {
            (State::Body | State::SubstitutionDef, Tr::Indent) => self.body_indent(context, next),
            (_, Tr::Blank) if state.is_body() || state == State::SubstitutionDef => Self::nop(next),
            (State::Body, Tr::Bullet) => self.body_bullet(m, context, next),
            (State::Body, Tr::Enumerator) => self.body_enumerator(m, context, next),
            (State::Body, Tr::FieldMarker) => self.body_field_marker(m, context, next),
            (State::Body, Tr::OptionMarker) => self.body_option_marker(m, context, next),
            (State::Body, Tr::Doctest) => self.body_doctest(context, next),
            (State::Body, Tr::LineBlock) => self.body_line_block(m, context, next),
            (State::Body, Tr::GridTableTop) => self.table_top(true, context, next),
            (State::Body, Tr::SimpleTableTop) => self.table_top(false, context, next),
            (State::Body, Tr::ExplicitMarkup) => self.body_explicit_markup(m, context, next),
            (State::Body, Tr::Anonymous) => self.body_anonymous(m, context, next),
            (State::Body, Tr::Line) => self.body_line(m, context, next),
            (State::Body, Tr::Text) => {
                *context = vec![m.line.clone()];
                Ok(Some(State::Text))
            }
            (State::BulletList, Tr::Bullet) => self.bullet_list_bullet(m, context, next),
            (State::DefinitionList, Tr::Text) => {
                *context = vec![m.line.clone()];
                Ok(Some(State::Definition))
            }
            (State::EnumeratedList, Tr::Enumerator) => self.enumerated_list_enumerator(m, context, next),
            (State::FieldList | State::ExtensionOptions, Tr::FieldMarker) => {
                self.field_list_field_marker(m, context, next)
            }
            (State::OptionList, Tr::OptionMarker) => self.option_list_option_marker(m, context, next),
            (State::LineBlock, Tr::LineBlock) => self.line_block_line_block(m, context, next),
            (State::Explicit, Tr::ExplicitMarkup) => self.explicit_explicit_markup(m, context, next),
            (State::Explicit, Tr::Anonymous) => self.explicit_anonymous(m, context, next),
            // `SpecializedBody` maps every other transition of its states to `invalid_input`.
            (s, _) if s.is_body() => self.invalid_input(),
            (State::SubstitutionDef, Tr::EmbeddedDirective) => self.embedded_directive(m, context),
            (State::SubstitutionDef, Tr::Text) => self.substitution_def_text(),
            (State::Text, Tr::Blank) => self.text_blank(context),
            (State::Text, Tr::Indent) => self.text_indent(context),
            (State::Text, Tr::Underline) => self.text_underline(m, context, next),
            (State::Text, Tr::Text) => self.text_text(context, next),
            (State::Definition, Tr::Indent) => self.definition_indent(context),
            (State::Line, Tr::Blank) => self.line_blank(context),
            (State::Line, Tr::Indent | Tr::Text) => self.line_text(m, context),
            (State::Line, Tr::Underline) => self.line_underline(context),
            (State::QuotedLiteralBlock, Tr::Blank) => {
                if context.is_empty() {
                    Ok(Some(next))
                } else {
                    Err(Flow::Eof)
                }
            }
            (State::QuotedLiteralBlock, Tr::Indent) => {
                self.previous_line(1);
                Err(Flow::Eof)
            }
            (State::QuotedLiteralBlock, Tr::InitialQuoted) => {
                self.quote = m.line.text.chars().next();
                self.initial_lineno = self.abs_line_number();
                *context = vec![m.line.clone()];
                Ok(Some(next))
            }
            (State::QuotedLiteralBlock, Tr::Quoted) => {
                context.push(m.line.clone());
                Ok(Some(next))
            }
            (State::QuotedLiteralBlock, Tr::Text) => {
                if !context.is_empty() {
                    self.previous_line(1);
                }
                Err(Flow::Eof)
            }
            _ => Err(Flow::Eof),
        }
    }

    /// Runs the `eof` method of `state`, which `StateMachine.run` calls when the lines end or a transition raises
    /// `EOFError`.
    pub(super) fn eof(&mut self, state: State, context: &mut Vec<Line>) -> R<()> {
        match state {
            State::Text => {
                if !context.is_empty() {
                    // `Text.eof` calls `self.blank(None, context, None)`.
                    self.text_blank(context)?;
                }
                Ok(())
            }
            State::Definition => {
                // `Definition.eof` (`states.py`, line 3054) steps back two lines.
                // The step back allows the parent machine to read them again.
                self.previous_line(2);
                Ok(())
            }
            State::Line => self.line_eof(context),
            State::QuotedLiteralBlock => {
                if context.is_empty() {
                    self.previous_line(1);
                } else {
                    let lines = StringList::new(context.clone());
                    self.skip_code(&lines);
                }
                Ok(())
            }
            State::Body
            | State::BulletList
            | State::DefinitionList
            | State::EnumeratedList
            | State::FieldList
            | State::OptionList
            | State::LineBlock
            | State::ExtensionOptions
            | State::Explicit
            | State::SubstitutionDef => Ok(()),
        }
    }

    /// Returns the context for the first line, which `RSTState.bof` returns: no line.
    pub(super) fn bof() -> Vec<Line> {
        Vec::new()
    }

    /// Ports `StateWS.blank` (`statemachine.py`, line 970), which is `State.nop`.
    fn nop(next: State) -> R<Out> {
        Ok(Some(next))
    }

    /// Ports `SpecializedBody.invalid_input`.
    /// The line ends the list, and the parent state reads it again.
    fn invalid_input(&mut self) -> R<Out> {
        self.previous_line(1);
        Err(Flow::Eof)
    }

    /// Records a child of the node that the machine fills, with the block of its paragraph when it is one.
    /// The first child and the last child decide what the lists record: the first paragraph of an item, and the
    /// paragraph before a list.
    /// A comment is a child too, but it ends no metadata.
    pub(super) fn note_node(&mut self, paragraph: Option<usize>, content: bool) {
        if self.children == 0 {
            self.first_paragraph = paragraph;
        }
        if !self.caption_seen {
            self.caption_seen = true;
            self.caption = paragraph;
        }
        self.children += 1;
        self.last_paragraph = paragraph;
        if content {
            self.memo.allows_metadata = false;
        }
    }

    /// Records a target or a pending node, which `Figure.run` skips before it looks for the caption.
    /// `Figure.run` skips `nodes.target` and `nodes.pending` (`directives/images.py`, line 166).
    /// The node is a child all the same, so it can still be the first child of a list item.
    /// Both are `Invisible`, which is `PreBibliographic`, so they end no metadata.
    pub(super) fn note_invisible(&mut self) {
        if self.children == 0 {
            self.first_paragraph = None;
        }
        self.children += 1;
        self.last_paragraph = None;
    }

    /// Marks each line of `lines` as code, so `line-length` does not measure it.
    pub(super) fn skip_code(&mut self, lines: &StringList) {
        self.skip_lines(lines, Skip::Code);
    }

    pub(super) fn skip_lines(&mut self, lines: &StringList, reason: Skip) {
        for line in &lines.data {
            // A line that the reader creates has the number 0 and no source line to mark.
            if let Some(number) = std::num::NonZeroU32::new(line.number).map(LineNumber::from) {
                self.memo.output.skips.insert(number, reason);
            }
        }
    }

    /// Adds the block of a text with the scope `scope`, and returns its index when it contains a run.
    pub(super) fn emit_block(&mut self, scope: Scope, runs: Vec<Run>) -> Option<usize> {
        if runs.is_empty() {
            return None;
        }
        let mut block = Block::of_runs(scope, runs);
        if let Some(number) = block.lead.content_starts.keys().next()
            && let Some(marker) = self.memo.list_marker_by_line.get(number)
        {
            block.lead = Arc::new(BlockLead::of_item_runs(&block.runs, marker));
        }
        self.memo.output.blocks.push(block);
        Some(self.memo.output.blocks.len() - 1)
    }

    /// Ports `RSTState.inline_text`.
    /// It reads the lines of a text as inline markup and emits them as a block.
    pub(super) fn inline_block(&mut self, scope: Scope, lines: &[Line]) -> Option<usize> {
        let text = Text::join(lines).rstrip();
        self.emit_block(scope, inliner::parse(&text, &self.memo.default_role))
    }

    /// Ports `RSTState.nested_parse` (`parsers/rst/states.py`, line 282) for a body that the machine reads as a node
    /// whose parent is `node`.
    /// `scope` is the scope of the blocks of the nested machine.
    /// The reader passes `match_titles` only in `nested_parse_titled`, for a content that Sphinx parses with titles.
    /// Every call in `states.py` leaves `match_titles` false.
    pub(super) fn nested_parse(&mut self, block: StringList, input_offset: i64, scope: Scope, node: Node) -> Nested {
        self.nested_parse_with(block, input_offset, scope, node, FieldMode::Plain)
    }

    /// Ports `RSTState.nested_parse` (`parsers/rst/states.py`, line 282), and allows the caller to choose the field
    /// lists that the nested machine reads.
    pub(super) fn nested_parse_with(
        &mut self,
        block: StringList,
        input_offset: i64,
        scope: Scope,
        node: Node,
        field_mode: FieldMode,
    ) -> Nested {
        if !self.memo.descend(self.opener) {
            return Nested::skipped(&block, input_offset);
        }
        let mut machine = Machine::new(&mut *self.memo, State::Body);
        machine.scope = scope;
        machine.node = node;
        machine.field_mode = field_mode;
        machine.run(block, input_offset);
        let nested = Nested {
            offset: machine.abs_line_offset(),
            first_paragraph: machine.first_paragraph,
            caption: machine.caption,
        };
        self.memo.ascend();
        nested
    }

    /// Ports `RSTState.nested_parse` (`parsers/rst/states.py`, line 282) with `match_titles=True`.
    /// Sphinx calls it in this way for a content with titles.
    /// `parse_content_to_nodes(allow_section_headings=True)` (`sphinx/util/docutils.py`, line 546) calls
    /// `nested_parse_to_nodes` (`sphinx/util/parsing.py`, line 18), and that runs `_fresh_title_style_context`.
    /// So the content has no title style and the section level 0, and the first style that it uses is level 1.
    /// `Only.run` (`sphinx/directives/other.py`, line 320) sets `memo.title_styles = []` and `memo.section_level = 0`
    /// directly, which has the same effect on the headings.
    /// `Only.run` also moves the sections to a higher place of the tree when their style matches one of the document.
    /// The reader retains no tree, so it retains the level that the nested parse produces.
    /// The styles of the surrounding text return when the content ends.
    pub(super) fn nested_parse_titled(
        &mut self,
        block: StringList,
        input_offset: i64,
        field_mode: FieldMode,
    ) -> Nested {
        if !self.memo.descend(self.opener) {
            return Nested::skipped(&block, input_offset);
        }
        let saved_styles = std::mem::take(&mut self.memo.title_styles);
        let scope = self.scope;
        let mut machine = Machine::new(&mut *self.memo, State::Body);
        machine.scope = scope;
        machine.node = Node::Titled;
        machine.match_titles = true;
        machine.field_mode = field_mode;
        machine.run(block, input_offset);
        let nested = Nested {
            offset: machine.abs_line_offset(),
            first_paragraph: machine.first_paragraph,
            caption: machine.caption,
        };
        self.memo.title_styles = saved_styles;
        self.memo.ascend();
        nested
    }

    /// Ports `RSTState.nested_list_parse` (`parsers/rst/states.py`, line 382).
    /// It returns the offset where the nested machine stopped, `blank_finish`, and the lines that a line block read.
    pub(super) fn nested_list_parse(
        &mut self,
        block: StringList,
        input_offset: i64,
        node: Node,
        initial_state: State,
        blank_finish: bool,
        extra: ListExtra,
    ) -> ListParse {
        let mut machine = Machine::new(&mut *self.memo, initial_state);
        machine.scope = self.scope;
        machine.field_mode = self.field_mode;
        machine.node = node;
        machine.blank_finish = blank_finish;
        machine.options = extra.options;
        machine.override_field_mode(extra.field_mode);
        if let Some((lastordinal, format, auto)) = extra.enumerated {
            machine.lastordinal = lastordinal;
            machine.format = format;
            machine.auto = auto;
        }
        machine.run(block, input_offset);
        ListParse {
            offset: machine.abs_line_offset(),
            blank_finish: machine.blank_finish,
            lines: machine.line_runs,
            values: machine.option_values,
        }
    }

    /// Ports `RSTState.section` (`parsers/rst/states.py`, line 426).
    fn section(&mut self, title: &Line, style: (Option<char>, char)) {
        if self.check_subsection(style) {
            self.new_subsection(title);
        }
    }

    /// Ports `RSTState.check_subsection` (`parsers/rst/states.py`, line 431).
    /// A section that a title opens has a level, and the title is not a title where the level skips one.
    /// docutils reports `Inconsistent title style` there, and the message contains the title only in a literal block.
    /// So the title produces no block.
    /// The nodes of the section are not part of the port, so the machine retains the depth of the sections it is in.
    /// `section_level_offset` of the machine is 0.
    /// The machines that open sections read the document, or a content with titles in a node with no section.
    /// That content starts with no title style, so `nested_parse` (line 352) assigns it the offset 0 too.
    fn check_subsection(&mut self, style: (Option<char>, char)) -> bool {
        let oldlevel = self.depth;
        let newlevel =
            self.memo.title_styles.iter().position(|known| *known == style).unwrap_or(self.memo.title_styles.len()) + 1;
        if newlevel > oldlevel + 1 {
            return false;
        }
        if newlevel <= oldlevel {
            self.depth = newlevel - 1;
        }
        if newlevel > self.memo.title_styles.len() {
            self.memo.title_styles.push(style);
        }
        true
    }

    /// Ports `RSTState.new_subsection` (`parsers/rst/states.py`, line 495): the section opens, and its title is a
    /// heading of the level of the section.
    fn new_subsection(&mut self, title: &Line) {
        self.depth += 1;
        // `Scope::Heading` represents the levels 1 to 6, so a deeper section has level 6.
        let level = u8::try_from(self.depth.min(6)).unwrap_or(6);
        let scope = nested_scope(self.scope, Scope::Heading(level));
        self.inline_block(scope, std::slice::from_ref(title));
        self.note_node(None, true);
    }

    /// Ports `RSTState.paragraph` (`parsers/rst/states.py`, line 511).
    /// It returns the block of the paragraph, and whether a literal block follows.
    /// The `::` at the end is not prose: `paragraph` omits it from the block, and a colon stays when text precedes it.
    fn paragraph(&mut self, lines: &[Line]) -> (Option<usize>, bool) {
        let data = Text::join(lines).rstrip();
        let (literalnext, text) = if ends_with_literal_marker(&data.s) {
            if data.s.chars().count() == 2 {
                return (None, true);
            }
            let chars: Vec<(usize, char)> = data.s.char_indices().collect();
            let before_marker = chars[chars.len() - 3];
            let text = if before_marker.1 == ' ' || before_marker.1 == '\n' {
                data.slice(0, before_marker.0).rstrip()
            } else {
                data.slice(0, chars[chars.len() - 1].0)
            };
            (true, text)
        } else {
            (false, data)
        };
        let scope = self.scope;
        let index = self.emit_block(scope, inliner::parse(&text, &self.memo.default_role));
        self.note_node(index, true);
        (index, literalnext)
    }

    /// Ports `Body.indent` (`parsers/rst/states.py`, line 1273): an indented block of text after a block that no list
    /// or marker consumes is a block quote.
    fn body_indent(&mut self, _context: &mut Vec<Line>, next: State) -> R<Out> {
        let (indented, _indent, line_offset, _blank_finish) = self.get_indented(false, true);
        self.block_quote(indented, line_offset);
        Ok(Some(next))
    }

    /// Ports `Body.block_quote` (`parsers/rst/states.py`, line 1283).
    /// A block quote contains a nested body, and an attribution after a blank line when its lines match.
    pub(super) fn block_quote(&mut self, mut indented: StringList, mut line_offset: i64) {
        while !indented.is_empty() {
            self.note_node(None, true);
            let (quote_lines, attribution, rest, new_line_offset) = Self::split_attribution(&indented, line_offset);
            let scope = nested_scope(self.scope, Scope::BlockQuote);
            self.nested_parse(quote_lines, line_offset, scope, Node::Other);
            if let Some(lines) = attribution {
                self.parse_attribution(&lines);
            }
            let Some(rest) = rest else {
                break;
            };
            indented = rest;
            line_offset = new_line_offset;
            while indented.data.first().is_some_and(|line| line.text.is_empty()) {
                indented = indented.slice_from(1);
                line_offset += 1;
            }
        }
    }

    /// Ports `Body.split_attribution` (`parsers/rst/states.py`, line 1310).
    /// It returns the lines of the block quote and the lines of the attribution without their marker.
    /// It also returns the lines after the attribution, and the offset of those lines.
    fn split_attribution(
        indented: &StringList,
        line_offset: i64,
    ) -> (StringList, Option<StringList>, Option<StringList>, i64) {
        let mut blank: Option<usize> = None;
        let mut nonblank_seen = false;
        for i in 0..indented.len() {
            let line = rstrip(&indented.data[i].text);
            if line.is_empty() {
                blank = Some(i);
                continue;
            }
            if nonblank_seen
                && blank.is_some_and(|at| at + 1 == i)
                && let Ok(Some(found)) = PATTERNS.attribution.captures(line)
            {
                let (attribution_end, indent) = Self::check_attribution(indented, i);
                if let Some(attribution_end) = attribution_end {
                    let mut a_lines = indented.slice(i, attribution_end);
                    let marker = char_len(&line[..found.get(0).map_or(0, |whole| whole.end())]);
                    a_lines.trim_left(marker, 0, 1);
                    a_lines.trim_left(indent, 1, usize::MAX);
                    let new_offset = line_offset + i64::try_from(attribution_end).unwrap_or(0);
                    return (
                        indented.slice(0, i),
                        Some(a_lines),
                        Some(indented.slice_from(attribution_end)),
                        new_offset,
                    );
                }
            }
            nonblank_seen = true;
        }
        (indented.clone(), None, None, 0)
    }

    /// Ports `Body.check_attribution` (`parsers/rst/states.py`, line 1345).
    /// It returns the end of the attribution and its indent, or no end when the lines of the attribution do not share
    /// one indent.
    /// The `else` of the `for` (`states.py`, lines 1360 to 1362) raises `i` once more when the loop never ran.
    /// So the end of an attribution on the last line is two lines after its start.
    /// The reader does the same, because the original does.
    fn check_attribution(indented: &StringList, attribution_start: usize) -> (Option<usize>, usize) {
        let mut indent: Option<usize> = None;
        let mut i = attribution_start + 1;
        let mut broke = false;
        for at in attribution_start + 1..indented.len() {
            i = at;
            let line = rstrip(&indented.data[at].text);
            if line.is_empty() {
                broke = true;
                break;
            }
            let line_indent = char_len(line) - char_len(lstrip(line));
            match indent {
                None => indent = Some(line_indent),
                Some(known) if known != line_indent => return (None, 0),
                Some(_) => {}
            }
        }
        if !broke {
            i += 1;
        }
        (Some(i), indent.unwrap_or(0))
    }

    /// Ports `Body.parse_attribution` (`parsers/rst/states.py`, line 1365): the attribution is text of the block quote.
    fn parse_attribution(&mut self, lines: &StringList) {
        let scope = nested_scope(self.scope, Scope::BlockQuote);
        self.inline_block(scope, &lines.data);
    }

    /// Ports `Body.bullet` (`parsers/rst/states.py`, line 1373).
    fn body_bullet(&mut self, m: &Match<'_>, context: &mut Vec<Line>, next: State) -> R<Out> {
        let bullet = m.line.text.chars().next().unwrap_or('-');
        self.start_list();
        let blank_finish = self.list_item(m);
        let parsed = self.nested_list_parse(
            self.rest_lines(),
            self.abs_line_offset() + 1,
            Node::BulletList(bullet),
            State::BulletList,
            blank_finish,
            ListExtra::default(),
        );
        self.goto_line(parsed.offset);
        self.end_list();
        *context = Vec::new();
        Ok(Some(next))
    }

    /// Opens a list for the record of the lists: the paragraph before it is the last paragraph of the machine.
    fn start_list(&mut self) {
        let lead = self.last_paragraph;
        self.memo.lists.push(BlockList { lead_block_index: lead, item_block_indices: Vec::new() });
        self.note_node(None, true);
    }

    fn end_list(&mut self) {
        if let Some(list) = self.memo.lists.pop() {
            self.memo.output.lists.push(list);
        }
    }

    /// Ports `Body.list_item` (`parsers/rst/states.py`, line 1392).
    /// It reads the body of the item, and returns `blank_finish`.
    /// The first paragraph of the body is the block that the list records for the item.
    fn list_item(&mut self, m: &Match<'_>) -> bool {
        self.list_item_at(m.line, m.end())
    }

    fn list_item_at(&mut self, line: &Line, end: usize) -> bool {
        let indent = char_len(&line.text[..end]);
        let (indented, line_offset, blank_finish);
        if line.text[end..].is_empty() {
            let (lines, _indent, offset, finish) = self.get_first_known_indented(indent, false, true, true);
            (indented, line_offset, blank_finish) = (lines, offset, finish);
        } else {
            self.memo.note_list_marker(line, end);
            (indented, line_offset, blank_finish) = self.get_known_indented(indent, false, true);
        }
        if !indented.is_empty() {
            let scope = nested_scope(self.scope, Scope::ListItem);
            let parsed = self.nested_parse(indented, line_offset, scope, Node::Other);
            if let (Some(first), Some(list)) = (parsed.first_paragraph, self.memo.lists.last_mut()) {
                list.item_block_indices.push(first);
            }
        }
        blank_finish
    }

    /// Ports `Body.enumerator` (`parsers/rst/states.py`, line 1407).
    fn body_enumerator(&mut self, m: &Match<'_>, context: &mut Vec<Line>, next: State) -> R<Out> {
        let Some((format, sequence, _text, ordinal)) = Self::parse_enumerator(m, None) else {
            return Err(Flow::Transition(Tr::Text));
        };
        if !self.is_enumerated_list_item(ordinal, sequence, format) {
            return Err(Flow::Transition(Tr::Text));
        }
        let enumtype = if sequence == "#" { "arabic" } else { sequence };
        self.start_list();
        let blank_finish = self.list_item(m);
        let parsed = self.nested_list_parse(
            self.rest_lines(),
            self.abs_line_offset() + 1,
            Node::EnumeratedList(enumtype),
            State::EnumeratedList,
            blank_finish,
            ListExtra { enumerated: Some((ordinal, format, sequence == "#")), ..ListExtra::default() },
        );
        self.goto_line(parsed.offset);
        self.end_list();
        *context = Vec::new();
        Ok(Some(next))
    }

    /// Ports `Body.parse_enumerator` (`parsers/rst/states.py`, line 1444).
    /// It returns the format, the sequence, the text of the enumerator and its ordinal.
    /// It returns `None` where docutils raises `ParserError`, which the patterns of the transition never allow.
    fn parse_enumerator(
        m: &Match<'_>,
        expected_sequence: Option<&str>,
    ) -> Option<(&'static str, &'static str, String, Option<i128>)> {
        let (format, whole, start, end) = ["parens", "rparen", "period"].into_iter().find_map(|format| {
            let text = m.named(format).filter(|text| !text.is_empty())?;
            // `enum.formatinfo` specifies `start` and `end` of the text.
            // `parens` drops both marks, and the others drop the last.
            let (start, end) = if format == "parens" { (1, 1) } else { (0, 1) };
            Some((format, text, start, end))
        })?;
        let chars: Vec<char> = whole.chars().collect();
        let text: String = chars.get(start..chars.len().checked_sub(end)?)?.iter().collect();
        let sequence = if text == "#" {
            Some("#")
        } else if let Some(expected) = expected_sequence {
            SEQUENCES.iter().copied().find(|sequence| *sequence == expected && sequence_matches(sequence, &text))
        } else if text == "i" {
            Some("lowerroman")
        } else if text == "I" {
            Some("upperroman")
        } else {
            None
        };
        let sequence = match sequence {
            Some(sequence) => sequence,
            None => SEQUENCES.iter().copied().find(|sequence| sequence_matches(sequence, &text))?,
        };
        let ordinal = match sequence {
            "#" => Some(1),
            // Python has integers of any size, and the reader has 128 bits.
            // A number with more than 38 digits saturates, so such an enumerator never continues a list.
            // No document has one, and `int(text)` of `parse_enumerator` (`states.py`, line 1444) has no limit.
            "arabic" => Some(text.parse::<i128>().unwrap_or(i128::MAX)),
            "loweralpha" => text.chars().next().map(|c| i128::from(u32::from(c)) - i128::from(u32::from('a')) + 1),
            "upperalpha" => text.chars().next().map(|c| i128::from(u32::from(c)) - i128::from(u32::from('A')) + 1),
            _ => roman_numerals::from_string(&text).map(i128::from),
        };
        Some((static_format(format), sequence, text, ordinal))
    }

    /// Ports `Body.is_enumerated_list_item` (`parsers/rst/states.py`, line 1499).
    /// A line is an item of a list when the next line is blank or indented, as `next_line[:1].strip()` tests.
    /// It is an item also when the next line contains the next enumerator.
    fn is_enumerated_list_item(&mut self, ordinal: Option<i128>, sequence: &str, format: &str) -> bool {
        let Some(ordinal) = ordinal else {
            return false;
        };
        if self.next_line(1).is_err() {
            self.previous_line(1);
            return true;
        }
        let next_line = self.current();
        self.previous_line(1);
        if next_line.text.chars().next().is_none_or(crate::parse::pytext::is_space) {
            return true;
        }
        // `make_enumerator(ordinal + 1, ...)` of `is_enumerated_list_item` has no limit in Python.
        // The reader saturates at the largest `i128`, so after that value the next enumerator is the same number.
        match make_enumerator(ordinal.saturating_add(1), sequence, format) {
            Some((next_enumerator, auto_enumerator)) => {
                next_line.text.starts_with(&next_enumerator) || next_line.text.starts_with(&auto_enumerator)
            }
            None => false,
        }
    }

    /// Ports `Body.field_marker` (`parsers/rst/states.py`, line 1564).
    fn body_field_marker(&mut self, m: &Match<'_>, context: &mut Vec<Line>, next: State) -> R<Out> {
        // The first field list of a file is metadata when only nodes of `PreBibliographic` precede it.
        // Those are comments, targets, substitution definitions and directives that produce no node or only such nodes.
        // The page of file-wide metadata calls the metadata a field list that precedes any other markup.
        // `MetadataCollector.process_doc` of Sphinx selects the first child of the document that is not
        // `PreBibliographic`.
        // Sphinx sets `doctitle_xform` to false, so a title opens a section and a field list after it is not metadata.
        // With its defaults, docutils promotes the title in its transform `DocTitle`.
        // Then its transform `DocInfo` accepts a field list after the title too, and the reader does not.
        // The reader applies the rule of Sphinx to every `.rst` file, because Sphinx is the standard tool.
        let is_metadata = self.node == Node::Section && std::mem::take(&mut self.memo.allows_metadata);
        let mode = if is_metadata { FieldMode::Metadata } else { self.field_mode };
        self.note_node(None, true);
        let blank_finish = self.field(m, mode);
        let parsed = self.nested_list_parse(
            self.rest_lines(),
            self.abs_line_offset() + 1,
            Node::Other,
            State::FieldList,
            blank_finish,
            ListExtra { field_mode: Some(mode), ..ListExtra::default() },
        );
        self.goto_line(parsed.offset);
        *context = Vec::new();
        Ok(Some(next))
    }

    /// Ports `Body.field` (`parsers/rst/states.py`, line 1581).
    /// It reads the field that starts at `m`, and returns `blank_finish`.
    pub(super) fn field(&mut self, m: &Match<'_>, mode: FieldMode) -> bool {
        let name = parse_field_marker(m.whole());
        let (indented, _indent, line_offset, blank_finish) =
            self.get_first_known_indented(char_len(&m.line.text[..m.end()]), false, true, true);
        if !indented.is_empty() {
            self.parse_field_body(indented, line_offset, &name, mode);
        }
        blank_finish
    }

    /// Ports `Body.parse_field_body` (`parsers/rst/states.py`, line 1604), and `ExtensionOptions.parse_field_body` for
    /// the options of a directive.
    /// The body of a field of the Python domain that contains a type is not prose.
    /// The body of a field of metadata is not prose either, except the abstract and the dedication.
    fn parse_field_body(&mut self, indented: StringList, offset: i64, name: &str, mode: FieldMode) {
        if self.current_state == State::ExtensionOptions {
            self.option_value(&indented, name);
            return;
        }
        if !super::fields::is_prose(mode, name) {
            return;
        }
        self.nested_parse(indented, offset, self.scope, Node::Other);
    }

    /// Ports `ExtensionOptions.parse_field_body` (`parsers/rst/states.py`, line 2759).
    /// Blank lines separate the parts of the value of an option, and each part is a paragraph.
    /// Some options of a directive, such as `alt` and `caption`, contain words for readers.
    /// The table of the directives names those options.
    fn option_value(&mut self, indented: &StringList, name: &str) {
        let name = option_name(name);
        let mut lines: Vec<Line> = Vec::new();
        let text_option = self.options.iter().find(|option| option.name == name).copied();
        let mut text = Vec::new();
        for line in indented.data.iter().chain(std::iter::once(&Line::default())) {
            if !is_blank(&line.text) {
                lines.push(line.clone());
            } else if !lines.is_empty() {
                if let Some(TextOption { scope, syntax, .. }) = text_option {
                    let text = Text::join(&lines).rstrip();
                    let runs = match syntax {
                        OptionSyntax::InlineMarkup => inliner::parse(&text, &self.memo.default_role),
                        OptionSyntax::Literal => inliner::literal_runs(&text),
                    };
                    self.emit_block(nested_scope(self.scope, scope), runs);
                }
                text.push(Text::join(&lines).s);
                lines = Vec::new();
            }
        }
        self.option_values.push((name, text.join("\n")));
    }

    /// Ports `Body.option_marker` (`parsers/rst/states.py`, line 1607).
    fn body_option_marker(&mut self, m: &Match<'_>, context: &mut Vec<Line>, next: State) -> R<Out> {
        self.note_node(None, true);
        match self.option_list_item(m) {
            Ok(blank_finish) => {
                let parsed = self.nested_list_parse(
                    self.rest_lines(),
                    self.abs_line_offset() + 1,
                    Node::Other,
                    State::OptionList,
                    blank_finish,
                    ListExtra::default(),
                );
                self.goto_line(parsed.offset);
                *context = Vec::new();
                Ok(Some(next))
            }
            Err(OptionError::Markup) => {
                // `Body.option_marker` treats the text as a block quote when the marker is wrong.
                let (indented, _indent, line_offset, _blank_finish) =
                    self.get_first_known_indented(char_len(&m.line.text[..m.end()]), false, true, true);
                self.block_quote(indented, line_offset);
                *context = Vec::new();
                Ok(Some(next))
            }
            Err(OptionError::Flow(flow)) => Err(flow),
        }
    }

    /// Ports `Body.option_list_item` (`parsers/rst/states.py`, line 1639).
    /// It returns `blank_finish`, an error for a marker that `parse_option_marker` rejects, and a correction to `text`
    /// where no description follows.
    pub(super) fn option_list_item(&mut self, m: &Match<'_>) -> Result<bool, OptionError> {
        let offset = self.abs_line_offset();
        if !parse_option_marker(m.whole()) {
            return Err(OptionError::Markup);
        }
        let (indented, _indent, line_offset, blank_finish) =
            self.get_first_known_indented(char_len(&m.line.text[..m.end()]), false, true, true);
        if indented.is_empty() {
            self.goto_line(offset);
            return Err(OptionError::Flow(Flow::Transition(Tr::Text)));
        }
        self.nested_parse(indented, line_offset, self.scope, Node::Other);
        Ok(blank_finish)
    }

    /// Ports `Body.doctest`.
    /// The lines before the next blank line are code.
    fn body_doctest(&mut self, context: &mut Vec<Line>, next: State) -> R<Out> {
        let (block, _unexpected) = self.get_text_block(false);
        self.skip_code(&block);
        self.note_node(None, true);
        *context = Vec::new();
        Ok(Some(next))
    }

    /// Ports `Body.line_block`.
    /// A line block is one block of the lines that start with a bar.
    fn body_line_block(&mut self, m: &Match<'_>, context: &mut Vec<Line>, next: State) -> R<Out> {
        self.note_node(None, true);
        let (first, blank_finish) = self.line_block_line(m);
        let mut lines = vec![first];
        if !blank_finish {
            let parsed = self.nested_list_parse(
                self.rest_lines(),
                self.abs_line_offset() + 1,
                Node::Other,
                State::LineBlock,
                false,
                ListExtra::default(),
            );
            self.goto_line(parsed.offset);
            lines.extend(parsed.lines);
        }
        self.emit_line_block(lines);
        *context = Vec::new();
        Ok(Some(next))
    }

    /// Adds the block of the lines of a line block, with a break at the end of each line but the last.
    pub(super) fn emit_line_block(&mut self, lines: Vec<Vec<Run>>) {
        let mut runs = Vec::new();
        for (index, line) in lines.into_iter().enumerate() {
            // Each line of a line block stays a line in the output, so the break between two lines is hard.
            // A line that continues on an indented line of the source breaks there softly, as a paragraph does.
            if index > 0 {
                runs.push(Run::hard_break());
            }
            runs.extend(line);
        }
        let scope = self.scope;
        self.emit_block(scope, runs);
    }

    /// Ports `Body.line_block_line` (`parsers/rst/states.py`, line 1736).
    /// It returns the runs of the text of the line, and `blank_finish`.
    fn line_block_line(&mut self, m: &Match<'_>) -> (Vec<Run>, bool) {
        let (indented, _indent, _offset, blank_finish) =
            self.get_first_known_indented(char_len(&m.line.text[..m.end()]), true, true, true);
        let text = Text::join(&indented.data);
        (inliner::parse(&text, &self.memo.default_role), blank_finish)
    }

    /// Ports `Body.table_top` (`parsers/rst/states.py`, line 1787), with `isolate_grid_table` and
    /// `isolate_simple_table`.
    /// The reader needs where the table ends, and the cells of the table produce no block.
    fn table_top(&mut self, grid: bool, context: &mut Vec<Line>, next: State) -> R<Out> {
        self.note_node(None, true);
        let first = self.line_offset;
        let _blank_finish = if grid { self.isolate_grid_table() } else { self.isolate_simple_table() };
        for offset in first..=self.line_offset {
            if let Some(number) =
                self.line_at(offset).and_then(|line| std::num::NonZeroU32::new(line.number)).map(LineNumber::from)
            {
                self.memo.output.skips.insert(number, Skip::Table);
            }
        }
        *context = Vec::new();
        Ok(Some(next))
    }

    /// Ports `Body.line` (`parsers/rst/states.py`, line 2542).
    fn body_line(&mut self, m: &Match<'_>, context: &mut Vec<Line>, next: State) -> R<Out> {
        if self.match_titles {
            *context = vec![m.line.clone()];
            return Ok(Some(State::Line));
        }
        let stripped = strip(&m.line.text);
        if stripped == "::" || char_len(stripped) < 4 {
            return Err(Flow::Transition(Tr::Text));
        }
        // A section title or a transition marker where none can be is an error message with the line.
        *context = Vec::new();
        self.note_node(None, true);
        Ok(Some(next))
    }

    /// Ports `BulletList.bullet` (`parsers/rst/states.py`, line 2663).
    fn bullet_list_bullet(&mut self, m: &Match<'_>, context: &mut Vec<Line>, next: State) -> R<Out> {
        if let Node::BulletList(bullet) = self.node
            && !m.line.text.starts_with(bullet)
        {
            return self.invalid_input();
        }
        self.blank_finish = self.list_item(m);
        *context = Vec::new();
        Ok(Some(next))
    }

    /// Ports `EnumeratedList.enumerator` (`parsers/rst/states.py`, line 2687).
    fn enumerated_list_enumerator(&mut self, m: &Match<'_>, context: &mut Vec<Line>, next: State) -> R<Out> {
        let enumtype = if let Node::EnumeratedList(enumtype) = self.node { enumtype } else { "arabic" };
        let Some((format, sequence, _text, ordinal)) = Self::parse_enumerator(m, Some(enumtype)) else {
            return self.invalid_input();
        };
        // `ordinal == self.lastordinal + 1` of `EnumeratedList.enumerator` has no overflow in Python.
        // The ordinal saturates at the largest `i128` (see `parse_enumerator`), so that value has no successor.
        // An enumerator after it never continues the list, where docutils continues it for a larger number.
        let in_order = sequence == "#"
            || (sequence == enumtype
                && !self.auto
                && ordinal
                    .is_some_and(|ordinal| self.lastordinal.is_some_and(|last| last.checked_add(1) == Some(ordinal))));
        if format != self.format || !in_order || !self.is_enumerated_list_item(ordinal, sequence, format) {
            return self.invalid_input();
        }
        if sequence == "#" {
            self.auto = true;
        }
        self.blank_finish = self.list_item(m);
        self.lastordinal = ordinal;
        *context = Vec::new();
        Ok(Some(next))
    }

    /// Ports `FieldList.field_marker` (`parsers/rst/states.py`, line 2711).
    fn field_list_field_marker(&mut self, m: &Match<'_>, context: &mut Vec<Line>, next: State) -> R<Out> {
        self.blank_finish = self.field(m, self.field_mode);
        *context = Vec::new();
        Ok(Some(next))
    }

    /// Ports `OptionList.option_marker` (`parsers/rst/states.py`, line 2723).
    fn option_list_option_marker(&mut self, m: &Match<'_>, context: &mut Vec<Line>, next: State) -> R<Out> {
        match self.option_list_item(m) {
            Ok(blank_finish) => {
                self.blank_finish = blank_finish;
                *context = Vec::new();
                Ok(Some(next))
            }
            Err(OptionError::Markup) => self.invalid_input(),
            Err(OptionError::Flow(flow)) => Err(flow),
        }
    }

    /// Ports `LineBlock.line_block` (`parsers/rst/states.py`, line 2777).
    fn line_block_line_block(&mut self, m: &Match<'_>, context: &mut Vec<Line>, next: State) -> R<Out> {
        let (runs, blank_finish) = self.line_block_line(m);
        self.line_runs.push(runs);
        self.blank_finish = blank_finish;
        *context = Vec::new();
        Ok(Some(next))
    }

    /// Ports `Text.blank` (`parsers/rst/states.py`, line 2846).
    /// It parses a paragraph of one line.
    fn text_blank(&mut self, context: &mut Vec<Line>) -> R<Out> {
        let lines = context.clone();
        let (_paragraph, literalnext) = self.paragraph(&lines);
        if literalnext {
            self.literal_block();
        }
        *context = Vec::new();
        Ok(Some(State::Body))
    }

    /// Ports `Text.indent`.
    /// A line with an indented block after it is a definition list item.
    fn text_indent(&mut self, context: &mut Vec<Line>) -> R<Out> {
        self.note_node(None, true);
        let blank_finish = self.definition_list_item(context);
        let parsed = self.nested_list_parse(
            self.rest_lines(),
            self.abs_line_offset() + 1,
            Node::Other,
            State::DefinitionList,
            blank_finish,
            ListExtra::default(),
        );
        self.goto_line(parsed.offset);
        *context = Vec::new();
        Ok(Some(State::Body))
    }

    /// Ports `Text.underline`.
    /// The line after a line of text is an underline, so the text is a title.
    /// The test `column_width(title) > len(underline)` compares a width in columns with a length in characters.
    /// The original does that (`states.py`, line 2888), and so does the reader.
    /// When an underline is shorter than the title and than four characters, the title remains text.
    fn text_underline(&mut self, m: &Match<'_>, context: &mut Vec<Line>, next: State) -> R<Out> {
        let title = context.first().map(Line::rstrip).unwrap_or_default();
        let underline = m.line.rstrip();
        if column_width(&title.text) > char_len(&underline.text) && char_len(&underline.text) < 4 {
            return Err(Flow::Transition(Tr::Text));
        }
        if !self.match_titles {
            // A title where none can be is an error message with its two lines.
            *context = Vec::new();
            self.note_node(None, true);
            return Ok(Some(next));
        }
        let style = (None, underline.text.chars().next().unwrap_or('='));
        context.clear();
        self.section(&title, style);
        Ok(Some(next))
    }

    /// Ports `Text.text`.
    /// The lines before the next blank line are a paragraph.
    #[expect(clippy::let_underscore_must_use, reason = "docutils ignores the end of the lines after a paragraph")]
    fn text_text(&mut self, context: &mut Vec<Line>, next: State) -> R<Out> {
        let (block, _unexpected) = self.get_text_block(true);
        let mut lines = context.clone();
        lines.extend(block.data);
        let (_paragraph, literalnext) = self.paragraph(&lines);
        if literalnext {
            // The machine moves to the blank line after the paragraph, and the end of the lines is no error.
            let _ = self.next_line(1);
            self.literal_block();
        }
        *context = Vec::new();
        Ok(Some(next))
    }

    /// Ports `Text.literal_block` (`parsers/rst/states.py`, line 2946): the indented block after a paragraph that ends
    /// with `::` is code.
    /// With no indented block, the lines can be a block of quoted lines.
    fn literal_block(&mut self) {
        let (mut indented, _indent, _offset, _blank_finish) = self.get_indented(false, true);
        while indented.data.last().is_some_and(|line| is_blank(&line.text)) {
            indented.trim_end(1);
        }
        if indented.is_empty() {
            self.quoted_literal_block();
            return;
        }
        self.skip_code(&indented);
        self.note_node(None, true);
    }

    /// Ports `Text.quoted_literal_block` (`parsers/rst/states.py`, line 2963): a machine with the state
    /// `QuotedLiteralBlock` reads the lines.
    fn quoted_literal_block(&mut self) {
        let abs_line_offset = self.abs_line_offset();
        let offset = usize::try_from(self.line_offset).unwrap_or(0);
        let block = self.input_lines.slice_from(offset);
        let mut machine = Machine::new(&mut *self.memo, State::QuotedLiteralBlock);
        machine.run(block, abs_line_offset);
        let new_abs_offset = machine.abs_line_offset();
        self.goto_line(new_abs_offset);
        self.note_node(None, true);
    }

    /// Ports `Text.definition_list_item` (`parsers/rst/states.py`, line 2975).
    /// The term and its classifiers are names, and the definition is a nested body.
    fn definition_list_item(&mut self, termline: &[Line]) -> bool {
        let (indented, _indent, line_offset, blank_finish) = self.get_indented(false, true);
        let scope = self.scope;
        self.nested_parse(indented, line_offset, scope, Node::Other);
        let _ = termline;
        blank_finish
    }

    /// Ports `Definition.indent` (`parsers/rst/states.py`, line 3059).
    fn definition_indent(&mut self, context: &mut Vec<Line>) -> R<Out> {
        self.blank_finish = self.definition_list_item(context);
        *context = Vec::new();
        Ok(Some(State::DefinitionList))
    }

    /// Ports `Line.eof` (`parsers/rst/states.py`, line 3075).
    fn line_eof(&mut self, context: &mut Vec<Line>) -> R<()> {
        let marker = context.first().map(|line| strip(&line.text).to_string()).unwrap_or_default();
        if char_len(&marker) < 4 {
            return self.state_correction(context, 1);
        }
        self.note_node(None, true);
        Ok(())
    }

    /// Ports `Line.blank`.
    /// The line after an overline is blank, so the overline is a transition.
    fn line_blank(&mut self, context: &mut Vec<Line>) -> R<Out> {
        let marker = context.first().map(|line| strip(&line.text).to_string()).unwrap_or_default();
        if char_len(&marker) < 4 {
            self.state_correction(context, 1)?;
        }
        self.note_node(None, true);
        *context = Vec::new();
        Ok(Some(State::Body))
    }

    /// Ports `Line.text` (`parsers/rst/states.py`, line 3101), which `Line.indent` shares.
    /// It parses an overline, a title and an underline.
    /// The reader needs the title, which is a heading of the level of its style.
    fn line_text(&mut self, m: &Match<'_>, context: &mut Vec<Line>) -> R<Out> {
        let overline_line = context.first().cloned().unwrap_or_default();
        let title = m.line.clone();
        if self.next_line(1).is_err() {
            if char_len(rstrip(&overline_line.text)) < 4 {
                self.state_correction(context, 2)?;
            }
            *context = Vec::new();
            self.note_node(None, true);
            return Ok(Some(State::Body));
        }
        let underline_line = self.current();
        let overline = rstrip(&overline_line.text).to_string();
        let underline = rstrip(&underline_line.text).to_string();
        let underline_ok = PATTERNS.line.is_match(&underline).unwrap_or(false);
        if !underline_ok || overline != underline {
            if char_len(rstrip(&overline_line.text)) < 4 {
                self.state_correction(context, 2)?;
            }
            *context = Vec::new();
            self.note_node(None, true);
            return Ok(Some(State::Body));
        }
        let title = title.rstrip();
        if column_width(&title.text) > char_len(&overline) && char_len(rstrip(&overline_line.text)) < 4 {
            self.state_correction(context, 2)?;
        }
        let style = (overline.chars().next(), underline.chars().next().unwrap_or('='));
        let title = title.slice_from(title.text.len() - lstrip(&title.text).len());
        self.section(&title, style);
        *context = Vec::new();
        Ok(Some(State::Body))
    }

    /// Ports `Line.underline`.
    /// The line after an overline is another line of adornment.
    fn line_underline(&mut self, context: &mut Vec<Line>) -> R<Out> {
        let overline = context.first().map(|line| rstrip(&line.text).to_string()).unwrap_or_default();
        if char_len(&overline) < 4 {
            self.state_correction(context, 1)?;
        }
        *context = Vec::new();
        self.note_node(None, true);
        Ok(Some(State::Body))
    }

    /// Ports `Line.state_correction` and `Line.short_overline`: the overline is text.
    /// The machine steps back `lines` lines and reads the line again in the state `Body` with the transition `text`.
    fn state_correction(&mut self, context: &mut Vec<Line>, lines: i64) -> R<()> {
        self.previous_line(lines);
        context.clear();
        Err(Flow::State(State::Body, Some(Tr::Text)))
    }

    /// Ports `SubstitutionDef.text` (`parsers/rst/states.py`, line 2828): a replacement with no directive is text,
    /// which no state reads again.
    fn substitution_def_text(&mut self) -> R<Out> {
        if !self.at_eof() {
            self.blank_finish = self.is_next_line_blank();
        }
        Err(Flow::Eof)
    }
}

/// This struct contains the attributes of the state that `nested_list_parse` starts.
#[derive(Clone, Copy, Default)]
pub(super) struct ListExtra {
    /// `enumerated` stores the attributes `lastordinal`, `format` and `auto` of `EnumeratedList`.
    pub(super) enumerated: Option<(Option<i128>, &'static str, bool)>,
    pub(super) field_mode: Option<FieldMode>,
    /// These options of the directive have values that contain words.
    pub(super) options: &'static [TextOption],
}

/// This is what `nested_list_parse` returns.
pub(super) struct ListParse {
    pub(super) offset: i64,
    pub(super) blank_finish: bool,
    /// Each entry contains the runs of one line of a line block.
    pub(super) lines: Vec<Vec<Run>>,
    /// Each entry stores the value of an option that a machine of the state `ExtensionOptions` read.
    pub(super) values: Vec<(String, String)>,
}

/// `OptionError` lists the ways in which `option_list_item` ends without an item.
pub(super) enum OptionError {
    /// `Markup` corresponds to `MarkupError`.
    Markup,
    /// `Flow` corresponds to `TransitionCorrection`.
    Flow(Flow),
}

/// Reports whether `data` ends in `::` that no backslash escapes: `re.search('(?<!\\)(\\\\)*::$', data)`.
/// It is the test of `RSTState.paragraph` for a paragraph that opens a literal block.
fn ends_with_literal_marker(data: &str) -> bool {
    static MARKER: LazyLock<Regex> = LazyLock::new(|| super::statemachine::searching(r"(?<!\\)(\\\\)*::$"));
    MARKER.is_match(data).unwrap_or(false)
}

/// Reports whether `text` is a well-formed enumerator of `sequence`, as `enum.sequenceregexps` tests it.
fn sequence_matches(sequence: &str, text: &str) -> bool {
    match sequence {
        "arabic" => !text.is_empty() && text.chars().all(|c| c.is_ascii_digit()),
        "loweralpha" => text.len() == 1 && text.chars().all(|c| c.is_ascii_lowercase()),
        "upperalpha" => text.len() == 1 && text.chars().all(|c| c.is_ascii_uppercase()),
        "lowerroman" => !text.is_empty() && text.chars().all(|c| "ivxlcdm".contains(c)),
        "upperroman" => !text.is_empty() && text.chars().all(|c| "IVXLCDM".contains(c)),
        _ => false,
    }
}

fn static_format(format: &str) -> &'static str {
    match format {
        "parens" => "parens",
        "rparen" => "rparen",
        _ => "period",
    }
}

/// Ports `Body.make_enumerator` (`parsers/rst/states.py`, line 1527).
/// It returns the text of the enumerator of `ordinal`, and the automatic one, with the marks of the format.
fn make_enumerator(ordinal: i128, sequence: &str, format: &str) -> Option<(String, String)> {
    let enumerator = match sequence {
        "#" => "#".to_string(),
        "arabic" => ordinal.to_string(),
        "loweralpha" | "upperalpha" => {
            if !(1..=26).contains(&ordinal) {
                return None;
            }
            let letter = char::from_u32(u32::try_from(ordinal).ok()? + u32::from('a') - 1)?;
            if sequence == "loweralpha" { letter.to_string() } else { letter.to_ascii_uppercase().to_string() }
        }
        _ => {
            let numeral = roman_numerals::to_uppercase(ordinal)?;
            if sequence == "lowerroman" { numeral.to_lowercase() } else { numeral }
        }
    };
    let (prefix, suffix) = match format {
        "parens" => ("(", ")"),
        "rparen" => ("", ")"),
        _ => ("", "."),
    };
    Some((format!("{prefix}{enumerator}{suffix} "), format!("{prefix}#{suffix} ")))
}

/// Ports `Body.parse_field_marker` (`parsers/rst/states.py`, line 1598): the name of a field is the text between its
/// colons.
fn parse_field_marker(matched: &str) -> String {
    let field = matched.get(1..).unwrap_or("");
    field[..field.rfind(':').unwrap_or(field.len())].to_string()
}

/// Returns the name of an option as `extract_options` of `docutils/utils/__init__.py` (line 301) reads it from the name
/// of the field: `field[0].astext().lower()`.
/// `Body.field` reads the name with `inline_text`, which removes each backslash with the whitespace after it, as
/// `unescape` of `docutils/nodes.py` (line 2973) does.
/// The reader reads no other inline markup in the name of an option.
fn option_name(raw: &str) -> String {
    let mut name = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some(' ' | '\n') | None => {}
                Some(next) => name.push(next),
            }
        } else {
            name.push(ch);
        }
    }
    name.to_lowercase()
}

/// Ports the split and the checks of `Body.parse_option_marker`.
/// It returns whether each option of the marker has one or two tokens.
/// The reader retains no node, so it retains only the verdict that docutils reaches by `MarkupError`.
fn parse_option_marker(matched: &str) -> bool {
    static SEPARATOR: LazyLock<Regex> = LazyLock::new(|| super::statemachine::searching(", (?![^<]*>)"));
    let text = rstrip(matched);
    let mut pieces = Vec::new();
    let mut last = 0;
    for found in SEPARATOR.find_iter(text).flatten() {
        pieces.push(&text[last..found.start()]);
        last = found.end();
    }
    pieces.push(&text[last..]);
    for piece in pieces {
        let mut tokens: Vec<String> =
            crate::parse::pytext::split_words(piece).into_iter().map(str::to_string).collect();
        let Some(first) = tokens.first().cloned() else {
            return false;
        };
        let first_parts: Vec<&str> = first.splitn(2, '=').collect();
        if first_parts.len() > 1 {
            tokens.splice(0..1, first_parts.into_iter().map(str::to_string));
        } else if char_len(&first) > 2
            && ((first.starts_with('-') && !first.starts_with("--")) || first.starts_with('+'))
        {
            let cut = crate::parse::pytext::byte_of_char(&first, 2);
            tokens.splice(0..1, [first[..cut].to_string(), first[cut..].to_string()]);
        }
        if tokens.len() > 1 && tokens[1].starts_with('<') && tokens.last().is_some_and(|last| last.ends_with('>')) {
            let joined = tokens[1..].join(" ");
            tokens.truncate(1);
            tokens.push(joined);
        }
        if tokens.is_empty() || tokens.len() > 2 {
            return false;
        }
    }
    true
}
