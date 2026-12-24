// SPDX-License-Identifier: MIT AND Apache-2.0 WITH Swift-exception
//! This module splits the lines of a comment into runs of Markdown, block directives and Doxygen commands.
//!
//! It ports the first phase of `Sources/Markdown/Parser/BlockDirectiveParser.swift` of swift-markdown: the types
//! `TrimmedLine`, `PendingBlockDirective`, `PendingDoxygenCommand`, `ParseContainer` and `ParseContainerStack`.
//! The second phase hands each run to the Markdown parser, and `docc.rs` does that with `comrak`.
//!
//! The port counts Unicode scalars where Swift counts `Character`s, which differ only for a grapheme cluster of several
//! scalars right at a delimiter.
//! Where a function looks odd, the doc comment of the Rust function names the function of the tool that does it.
//!
//! This file ports code of Swift, swift-markdown and swift-docc (Apache License 2.0), and Tersely changed it.

use std::ops::Range;

use crate::parse::nesting::MAX_LEVELS;

/// This struct is a part of one line of the text, as `TrimmedLine` is: the byte `range` of the line at `line_index`.
/// When the parser stores a trimmed line in a `Piece`, the bytes before `range.start` are indent or syntax.
/// The parser has consumed those bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Piece {
    pub(super) line_index: usize,
    pub(super) range: Range<usize>,
}

/// This struct is a line that the parser scans: `TrimmedLine`.
#[derive(Clone, Copy, Debug)]
struct Trimmed<'a> {
    /// This is the whole line, `untrimmedText`.
    text: &'a str,
    /// This is the byte offset of the scan, `parseIndex`.
    at: usize,
    line_index: usize,
}

impl<'a> Trimmed<'a> {
    fn rest(&self) -> &'a str {
        &self.text[self.at..]
    }

    fn piece(&self) -> Piece {
        Piece { line_index: self.line_index, range: self.at..self.text.len() }
    }

    /// Reports whether the rest of the line is empty or contains only blanks: `isEmptyOrAllWhitespace`.
    fn is_blank(&self) -> bool {
        self.rest().bytes().all(|byte| matches!(byte, b' ' | b'\t'))
    }

    /// Returns the columns of the indent of the whole line, where a tab advances to the next multiple of 4:
    /// `indentationColumnCount`.
    fn indentation_columns(&self) -> usize {
        self.text
            .bytes()
            .take_while(|byte| matches!(byte, b' ' | b'\t'))
            .fold(0, |count, byte| if byte == b'\t' { (count + 4) & !0b11 } else { count + 1 })
    }

    /// Reports whether the line opens with a fence: `isProbablyCodeFence`.
    fn is_probably_code_fence(&self) -> bool {
        let rest = self.rest().trim_start_matches([' ', '\t']);
        rest.starts_with("```") || rest.starts_with("~~~")
    }

    /// Consumes `count` characters from the start of the rest: `take`.
    fn take(&mut self, count: usize, allow_empty: bool) -> Option<Range<usize>> {
        let length = self.rest().chars().take(count).map(char::len_utf8).sum::<usize>();
        if !allow_empty && length == 0 {
            return None;
        }
        let range = self.at..self.at + length;
        self.at += length;
        Some(range)
    }

    /// Consumes the characters of the rest up to the first one that `stop` names.
    /// This ports `lex(until:allowEscape:allowQuote:allowEmpty:)`.
    /// With `allow_escape`, a backslash includes the character after it in the consumed range.
    /// With `allow_quote`, a quotation mark starts a quoted part that ends at the next quotation mark.
    fn lex_until(
        &mut self,
        mut stop: impl FnMut(char) -> bool,
        allow_escape: bool,
        allow_quote: bool,
        allow_empty: bool,
    ) -> Option<Range<usize>> {
        let (mut count, mut is_escaped, mut is_quoted) = (0, false, false);
        for ch in self.rest().chars() {
            if is_escaped {
                is_escaped = false;
            } else if allow_escape && ch == '\\' {
                is_escaped = true;
            } else if is_quoted {
                is_quoted = ch != '"';
            } else if allow_quote && ch == '"' {
                is_quoted = true;
            } else if stop(ch) {
                break;
            }
            count += 1;
        }
        if !allow_empty && count == 0 {
            return None;
        }
        self.take(count, allow_empty)
    }

    /// Consumes the character `ch` when the rest opens with it: `lex(_:allowEscape:)`.
    fn lex(&mut self, ch: char) -> Option<Range<usize>> {
        self.rest().starts_with(ch).then(|| self.take(1, false)).flatten()
    }

    /// Consumes the blanks that open the rest, at most `max` of them: `lexWhitespace(maxLength:)`.
    fn lex_whitespace(&mut self, max: Option<usize>) -> Option<Range<usize>> {
        let mut left = max.unwrap_or(usize::MAX);
        self.lex_until(
            |ch| {
                if left == 0 || !matches!(ch, ' ' | '\t') {
                    return true;
                }
                left -= 1;
                false
            },
            false,
            false,
            false,
        )
    }
}

/// This enum is the place of a block directive in its text: `PendingBlockDirective.ParseState`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    ArgumentsStart,
    ArgumentsText,
    ArgumentsEnd,
    ContentsStart,
    Contents,
    Done,
}

/// This struct is a block directive that the scan has opened: `PendingBlockDirective`.
#[derive(Clone, Debug)]
pub(super) struct Directive {
    state: State,
    /// This stores the columns of the indent before the `@`: `atIndentationColumnCount`.
    at_indent: usize,
    /// This stores the columns of the indent of the first line inside the directive: `innerIndentationColumnCount`.
    inner_indent: Option<usize>,
    /// This is the name of the directive, without its `@`: `name`.
    pub(super) name: Piece,
    /// This stores the segments of the lines that contain the arguments: `argumentsText`.
    pub(super) arguments: Vec<Piece>,
    /// This is the content after `{` on the opening line of a directive, such as `text` in `@Small { text }` or
    /// `@Small { text`.
    /// The tool calls it `pendingLine`.
    pending: Option<Piece>,
    /// This is the rest of the opening line when the name has neither `(` nor `{` after it, such as `Other thing` in
    /// `@see Other thing`.
    /// No page describes a directive that opens with neither `(` nor `{` after its name.
    /// `parseBlockDirectiveOpening` of swift-markdown ea1d88b calls the rest "garbage after a block directive opening".
    /// It accepts the line without reading the rest.
    /// The text is words that an author wrote in a place that no page describes, so the reader treats it as prose.
    pub(super) tail: Option<Piece>,
    pub(super) children: Vec<Node>,
}

impl Directive {
    /// Returns the columns that the lines inside the directive lose: `indentationColumnCount`.
    pub(super) fn indentation(&self) -> usize {
        self.inner_indent.unwrap_or(self.at_indent)
    }

    /// Reports whether the directive expects its content, or its closing brace: `isAwaitingChildContent`.
    fn is_awaiting_child_content(&self) -> bool {
        self.state == State::Contents
    }

    /// Sets the indent of the content from `line` when the directive has none yet: `updateIndentation(for:)`.
    fn update_indentation(&mut self, line: &Trimmed<'_>) {
        if self.inner_indent.is_none() && !line.is_blank() {
            self.inner_indent = Some(line.indentation_columns());
        }
    }

    /// Continues in the state `argumentsStart`: `parseArgumentsStart(from:)`.
    fn parse_arguments_start(&mut self, mut line: Trimmed<'_>) -> bool {
        line.lex_whitespace(None);
        if line.lex('(').is_some() {
            self.state = State::ArgumentsText;
            // The text after the parenthesis counts as accepted, whatever it contains.
            self.parse_arguments_text(line);
            true
        } else {
            self.state = State::ContentsStart;
            if !line.rest().starts_with('{') && !line.is_blank() {
                self.tail = Some(line.piece());
            }
            self.parse_contents_start(line)
        }
    }

    /// Continues in the state `argumentsText`: `parseArgumentsText(from:)`.
    fn parse_arguments_text(&mut self, mut line: Trimmed<'_>) -> bool {
        let mut accepted = false;
        if let Some(range) = line.lex_until(|ch| ch == ')', true, true, false) {
            self.arguments.push(Piece { line_index: line.line_index, range });
            accepted = true;
        }
        if line.rest().starts_with(')') {
            self.state = State::ArgumentsEnd;
            accepted = self.parse_arguments_end(line);
        }
        accepted
    }

    /// Continues in the state `argumentsEnd`: `parseArgumentsEnd(from:)`.
    fn parse_arguments_end(&mut self, mut line: Trimmed<'_>) -> bool {
        line.lex_whitespace(None);
        if line.lex(')').is_some() {
            self.state = State::ContentsStart;
            self.parse_contents_start(line);
            true
        } else {
            false
        }
    }

    /// Continues in the state `contentsStart`: `parseContentsStart(from:)`.
    fn parse_contents_start(&mut self, mut line: Trimmed<'_>) -> bool {
        line.lex_whitespace(None);
        if line.lex('{').is_some() {
            self.state = State::Contents;
            self.parse_contents_end(line);
            true
        } else {
            false
        }
    }

    /// Continues in the state `contents`: `parseContentsEnd(from:)`.
    ///
    /// A line whose first non-blank character is `}` closes the directive.
    /// A line whose last bytes are `}` closes the directive too, with the text before the brace as its content.
    /// But the function says that it accepted no line.
    /// The caller of the first line of a directive retains that content, and any other caller drops it.
    /// A line that has the text after `{` and no `}` at its end passes that text to the caller of the first line too.
    /// swift-markdown ignores that text.
    /// Its comment in `BlockDirectiveParser.swift`, lines 170 to 199, says that `@xx { yy` ignores `yy`.
    /// A run of it shows the same for an unclosed directive and for a `}` that ends a line of content.
    /// No document describes the place after the `{`, so the words that an author wrote there are prose.
    /// The author fixes those words.
    /// The `}` is a character of the syntax, so this function removes both the brace and the blanks after it.
    /// `dropLast(trailingWhiteSpaceCount + 1)` of swift-markdown counts the blanks before the `}`.
    /// `dropLast(trailingWhiteSpaceCount + 1)` retains a `}` that blanks follow.
    fn parse_contents_end(&mut self, mut line: Trimmed<'_>) -> bool {
        line.lex_whitespace(None);
        if line.lex('}').is_some() {
            self.state = State::Done;
            return true;
        }
        let rest = line.rest();
        let content = rest.trim_end_matches([' ', '\t']);
        if !rest.is_empty() && content.ends_with('}') {
            let inner = content[..content.len() - 1].trim_end_matches([' ', '\t']);
            self.pending = Some(Piece { line_index: line.line_index, range: line.at..line.at + inner.len() });
            self.inner_indent = Some(line.text[..line.at].chars().count());
            self.state = State::Done;
        } else if !content.is_empty() {
            self.pending = Some(Piece { line_index: line.line_index, range: line.at..line.at + content.len() });
        }
        false
    }

    /// Accepts a line into the directive, and reports whether it did: `accept(_:)`.
    fn accept(&mut self, line: Trimmed<'_>) -> bool {
        match self.state {
            State::ArgumentsStart => self.parse_arguments_start(line),
            State::ArgumentsText => self.parse_arguments_text(line),
            State::ArgumentsEnd => self.parse_arguments_end(line),
            State::ContentsStart => self.parse_contents_start(line),
            State::Contents => self.parse_contents_end(line),
            State::Done => false,
        }
    }
}

/// This struct is a Doxygen command that the scan has opened: `PendingDoxygenCommand`.
/// It has no field for `CommandKind`.
/// Apart from the debug output of `ParseContainer.Printer`, swift-markdown reads that kind only in the second phase.
/// There it chooses the type of the node, and this module does not port that phase.
#[derive(Clone, Debug)]
pub(super) struct Doxygen {
    /// This stores the characters of the indent before the `@`: `atSignIndentation`.
    at_indent: usize,
    /// This stores the columns of the indent of the first later line that is not blank: `innerIndentation`.
    inner_indent: Option<usize>,
    /// This stores the rest of the first line, after the head, and the lines that follow: the text of the command.
    pub(super) lines: Vec<Piece>,
}

impl Doxygen {
    /// Returns the indent adjustment for the lines of the command: `indentationAdjustment`.
    /// When no later line sets `inner_indent`, this returns `at_indent`, which counts characters rather than columns.
    pub(super) fn indentation(&self) -> usize {
        self.inner_indent.unwrap_or(self.at_indent)
    }

    /// Adds a line to the command: `addLine(_:)`.
    fn add_line(&mut self, line: &Trimmed<'_>) {
        let first_line_index = self.lines.first().map(|piece| piece.line_index);
        if self.inner_indent.is_none() && Some(line.line_index) != first_line_index && !line.is_blank() {
            self.inner_indent = Some(line.indentation_columns());
        }
        self.lines.push(line.piece());
    }
}

/// This enum is a node of the tree that the scan produces: `ParseContainer`.
#[derive(Clone, Debug)]
pub(super) enum Node {
    /// This is a run of lines of Markdown: `lineRun`.
    Run {
        lines: Vec<Piece>,
        is_in_fence: bool,
    },
    Directive(Directive),
    Doxygen(Doxygen),
}

/// This struct is the stack of the open nodes: `ParseContainerStack`.
/// `root` stores the nodes that closed at the top level, and `open` stores the open nodes.
struct Stack {
    root: Vec<Node>,
    open: Vec<Node>,
    /// This is the `@` of the first directive past the limit of nesting, and the scan stops there.
    nesting_overflow: Option<Piece>,
}

impl Stack {
    fn is_in_block_directive(&self) -> bool {
        self.open.iter().any(|node| matches!(node, Node::Directive(directive) if directive.state == State::Contents))
    }

    /// Returns the columns that the lines of the top node lose: `top.indentationAdjustment(under:)`.
    fn top_adjustment(&self) -> usize {
        match self.open.last() {
            None => 0,
            Some(Node::Run { .. }) => match self.open.len().checked_sub(2).and_then(|index| self.open.get(index)) {
                Some(Node::Directive(parent)) => parent.indentation(),
                _ => 0,
            },
            Some(Node::Directive(directive)) => directive.indentation(),
            Some(Node::Doxygen(command)) => command.indentation(),
        }
    }

    fn is_in_fence(&self) -> bool {
        matches!(self.open.last(), Some(Node::Run { is_in_fence: true, .. }))
    }

    /// Reports whether `line` is a fence or an indented line of code: `isCodeFenceOrIndentedCodeBlock(on:)`.
    fn is_code(&self, line: &Trimmed<'_>) -> bool {
        let relative =
            i64::try_from(line.indentation_columns()).unwrap_or(0) - i64::try_from(self.top_adjustment()).unwrap_or(0);
        relative >= 4 || line.is_probably_code_fence() || self.is_in_fence()
    }

    /// Tries to open a block directive on `line`: `parseBlockDirectiveOpening(on:)`.
    fn directive_opening(&self, line: Trimmed<'_>) -> Option<Directive> {
        if self.is_code(&line) {
            return None;
        }
        let mut rest = line;
        rest.lex_whitespace(None);
        rest.lex('@')?;
        let name = rest.lex_until(|ch| matches!(ch, '(' | ')' | ',' | ':' | '{' | ' ' | '\t'), false, false, false)?;
        let mut directive = Directive {
            state: State::ArgumentsStart,
            at_indent: line.indentation_columns(),
            inner_indent: None,
            name: Piece { line_index: line.line_index, range: name },
            arguments: Vec::new(),
            pending: None,
            tail: None,
            children: Vec::new(),
        };
        // The rest of the line can contain anything, and the directive opens anyway.
        directive.accept(rest);
        Some(directive)
    }

    /// Tries to open a Doxygen command on `line`: `parseDoxygenCommandOpening(on:)`.
    /// No page of the authoring guide describes a Doxygen command.
    /// So the commands that this function of swift-markdown ea1d88b reads are the whole list.
    /// Each other command stays text.
    fn doxygen_opening(&self, line: Trimmed<'_>) -> Option<Doxygen> {
        if self.is_in_block_directive() || self.is_in_fence() || self.is_code(&line) {
            return None;
        }
        let mut rest = line;
        let indent = rest.lex_whitespace(None);
        rest.lex_until(|ch| ch != '@' && ch != '\\', false, false, false)?;
        let name = rest.lex_until(char::is_whitespace, false, false, false)?;
        rest.lex_whitespace(None);
        match rest.text[name.clone()].to_lowercase().as_str() {
            "discussion" | "note" | "brief" | "abstract" | "return" | "returns" | "result" => {}
            // The name of the parameter follows the command.
            "param" => {
                rest.lex_until(char::is_whitespace, false, false, false)?;
                rest.lex_whitespace(None);
            }
            _ => return None,
        }
        let at_indent = indent.map_or(0, |range| line.text[range].chars().count());
        // The rest of the first line is on the line of the `@`, so it decides no indent.
        Some(Doxygen { at_indent, inner_indent: None, lines: vec![rest.piece()] })
    }

    /// Closes the top node into the one below it: `closeTop()`.
    fn close_top(&mut self) {
        let Some(node) = self.open.pop() else {
            return;
        };
        match self.open.last_mut() {
            Some(Node::Directive(parent)) => parent.children.push(node),
            _ => self.root.push(node),
        }
    }

    fn push(&mut self, node: Node) {
        self.open.push(node);
    }

    /// Returns the nodes of a closed stack, which `closeAll()` has closed.
    fn finish(mut self) -> Vec<Node> {
        while !self.open.is_empty() {
            self.close_top();
        }
        self.root
    }

    /// Updates the indent of the directive that contains the top node: `updateIndentation(for:)` of the stack.
    /// A run and a Doxygen command pass the line to their parent, and a directive receives the line itself.
    fn update_indentation(&mut self, line: &Trimmed<'_>) {
        let top = self.open.len().saturating_sub(1);
        let target = match self.open.get(top) {
            Some(Node::Directive(_)) => Some(top),
            Some(_) => top.checked_sub(1),
            None => None,
        };
        if let Some(Node::Directive(directive)) = target.and_then(|at| self.open.get_mut(at)) {
            directive.update_indentation(line);
        }
    }

    /// Processes a line on the stack: `accept(_:)`.
    /// The line opens a Doxygen command or a block directive, or closes the nodes that a `}` closes.
    /// Otherwise it joins the run, the directive or the command that is open.
    fn accept(&mut self, line: Trimmed<'_>) {
        if self.nesting_overflow.is_some() {
            return;
        }
        if line.is_blank() {
            match self.open.last() {
                Some(Node::Directive(directive))
                    if matches!(directive.state, State::ArgumentsStart | State::ContentsStart | State::Done) =>
                {
                    self.close_top();
                }
                Some(Node::Doxygen(_)) => self.close_top(),
                _ => {}
            }
        }
        if let Some(command) = self.doxygen_opening(line) {
            if !self.open.is_empty() {
                self.close_top();
            }
            self.push(Node::Doxygen(command));
            return;
        }
        self.update_indentation(&line);
        // A `}` closes the innermost directive that expects its content, and everything inside it.
        if !self.is_code(&line) {
            let mut brace = line;
            brace.lex_whitespace(None);
            if brace.lex('}').is_some()
                && let Some(count) = self.open.iter().rev().position(
                    |node| matches!(node, Node::Directive(directive) if directive.is_awaiting_child_content()),
                )
            {
                for _ in 0..count {
                    self.close_top();
                }
            }
        }
        if let Some(mut directive) = self.directive_opening(line) {
            match self.open.last() {
                None => {}
                Some(Node::Directive(previous)) if previous.state == State::Contents => {}
                // A directive that follows a run, a command or a directive that is not its parent is a sibling.
                Some(_) => self.close_top(),
            }
            // The check runs where a directive opens, so no input nests the stack of the scan deeper than the limit.
            let open_directives = self.open.iter().filter(|node| matches!(node, Node::Directive(_))).count();
            if open_directives >= MAX_LEVELS {
                let at_sign_offset = directive.name.range.start.saturating_sub(1);
                self.nesting_overflow =
                    Some(Piece { line_index: directive.name.line_index, range: at_sign_offset..at_sign_offset + 1 });
                return;
            }
            let pending = directive.pending.take();
            let is_done = directive.state == State::Done;
            self.push(Node::Directive(directive));
            if let Some(piece) = pending {
                self.push(Node::Run { lines: vec![piece], is_in_fence: false });
            }
            if is_done {
                self.close_top();
            }
            return;
        }
        let is_code = self.is_code(&line);
        match self.open.pop() {
            None => self.push(Node::Run { lines: vec![line.piece()], is_in_fence: line.is_probably_code_fence() }),
            Some(Node::Run { mut lines, is_in_fence }) => {
                lines.push(line.piece());
                self.push(Node::Run { lines, is_in_fence: is_in_fence != line.is_probably_code_fence() });
            }
            Some(Node::Doxygen(mut command)) => {
                command.add_line(&line);
                self.push(Node::Doxygen(command));
            }
            Some(Node::Directive(directive)) => {
                // A directive that refuses the line is still the one that the stack contains: the tool works on a copy.
                let mut copy = directive.clone();
                let is_accepted =
                    copy.state != State::Done && (copy.state == State::ArgumentsText || !is_code) && copy.accept(line);
                if is_accepted {
                    let is_done = copy.state == State::Done;
                    self.push(Node::Directive(copy));
                    if is_done {
                        self.close_top();
                    }
                } else {
                    self.push(Node::Directive(directive));
                    // `parse_contents_end` can set `copy.state` to `State::Done` while returning `false`.
                    // `swift-markdown` inspects its local copy in that branch.
                    if !copy.is_awaiting_child_content() {
                        self.close_top();
                    }
                    self.push(Node::Run { lines: vec![line.piece()], is_in_fence: line.is_probably_code_fence() });
                }
            }
        }
    }
}

/// Splits `lines`, the lines of the text, into the nodes under the root: `ParseContainer.init(parsingHierarchyFrom:)`.
/// It returns the `@` of the first directive past the nesting limit instead, and the comment produces no block.
pub(super) fn scan(lines: &[&str]) -> Result<Vec<Node>, Piece> {
    let mut stack = Stack { root: Vec::new(), open: Vec::new(), nesting_overflow: None };
    for (line_index, text) in lines.iter().enumerate() {
        stack.accept(Trimmed { text, at: 0, line_index });
    }
    match stack.nesting_overflow {
        Some(opener) => Err(opener),
        None => Ok(stack.finish()),
    }
}

/// This struct is an argument of a block directive: `DirectiveArgument`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Argument {
    /// This is the name, as a range of the line, and the first argument can omit it.
    pub(super) name: Option<Range<usize>>,
    /// This is the value, without the quotation marks that wrap it.
    pub(super) value: Piece,
}

/// Parses a literal, quoted or not, from `line`: `LineSegment.parseLiteral(from:parseErrors:)`.
/// A quoted literal ends at the next quotation mark.
/// An unquoted literal ends at a comma, an ASCII space, a colon, a closing parenthesis, or an opening brace.
/// In both, a backslash includes the character after it in the literal, and the literal retains the backslash.
fn parse_literal(line: &mut Trimmed<'_>) -> Option<Range<usize>> {
    line.lex_whitespace(None);
    if line.rest().starts_with('"') {
        line.take(1, false);
        let contents = line.lex_until(|ch| ch == '"', true, false, true);
        line.lex('"');
        contents
    } else {
        line.lex_until(|ch| matches!(ch, ',' | ' ' | ':' | ')' | '{'), true, false, false)
    }
}

/// Skips what follows a literal that did not parse, up to the next comma: the recovery in
/// `LineSegment.parseNameValueArguments`.
fn skip_to_comma(line: &mut Trimmed<'_>) {
    while line.lex(',').is_some() {}
    line.lex_until(|ch| ch == ',', false, false, false);
}

/// Returns the arguments that the segments `segments` of the arguments of a directive contain:
/// `DirectiveArgumentText.parseNameValueArguments(parseErrors:)`.
/// The first argument of each segment has no name when a comma follows it or it is the only argument of that segment.
/// Each other argument is a name and a value separated by a colon.
pub(super) fn arguments(lines: &[&str], segments: &[Piece]) -> Vec<Argument> {
    let mut res: Vec<Argument> = Vec::new();
    for segment in segments {
        // `LineSegment.parseNameValueArguments` starts a list of arguments for each segment, so the first argument of
        // each segment can have no name.
        // `DirectiveArgumentText.parseNameValueArguments` joins the lists after that.
        let segment_start_len = res.len();
        let mut line = Trimmed {
            text: &lines[segment.line_index][..segment.range.end],
            at: segment.range.start,
            line_index: segment.line_index,
        };
        line.lex_whitespace(None);
        while !line.is_blank() {
            let start_offset = line.at;
            let Some(first) = parse_literal(&mut line) else {
                skip_to_comma(&mut line);
                if line.at == start_offset {
                    break;
                }
                continue;
            };
            let (name, value) = if res.len() == segment_start_len && (line.is_blank() || line.rest().starts_with(',')) {
                (None, first)
            } else {
                line.lex(':');
                let Some(second) = parse_literal(&mut line) else {
                    skip_to_comma(&mut line);
                    continue;
                };
                (Some(first), second)
            };
            line.lex_whitespace(None);
            line.lex(',');
            res.push(Argument { name, value: Piece { line_index: segment.line_index, range: value } });
            line.lex_whitespace(None);
        }
    }
    res
}
