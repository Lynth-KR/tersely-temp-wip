// SPDX-License-Identifier: MIT AND Ruby
//! This module ports the block structure of `RDoc::Markup::Parser`, the parser of the default markup of YARD.
//!
//! The port follows `lib/rdoc/markup/parser.rb` of rdoc 6.6.3.1: `tokenize`, `parse`, `build_paragraph`,
//! `build_verbatim`, `build_heading`, and `build_list`.
//! It builds no document: it records which lines of the text hold verbatim text, a heading, or markup of its own.
//! The text has no fences and no indented code of Markdown.
//! A line that starts in a column right of the one of its block is verbatim, whatever lies above it.

use std::cmp::Ordering;
use std::sync::LazyLock;

use regex::Regex;

/// This enum gives what the parser makes of a line of the text, when the line is no plain paragraph text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Mark {
    /// The line belongs to a verbatim block, which `RDoc` renders as code.
    Verbatim,
    /// The line holds syntax and no text: a rule, a block quote opener, or a heading marker without its text.
    Syntax,
    /// The line is a heading, and the byte of its text starts at the byte of the line.
    Heading(usize),
    /// The line opens a list item with a label (`[term]` or `term::`), and the byte of the text after the label.
    /// `RDoc` renders the label as the term of a definition list, with the description as its text.
    Label(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Newline,
    Header,
    Rule,
    Bullet,
    Lalpha,
    Number,
    Ualpha,
    Label,
    Note,
    Blockquote,
    Text,
    Break,
}

impl Kind {
    /// Reports whether the token starts a list item, as `LIST_TOKENS` does.
    fn is_list(self) -> bool {
        matches!(self, Self::Bullet | Self::Lalpha | Self::Number | Self::Ualpha | Self::Label | Self::Note)
    }
}

#[derive(Clone, Copy, Debug)]
struct Token {
    kind: Kind,
    /// The column counts characters from the start of the line, as `MyStringScanner` counts them.
    column: usize,
    /// The offset is the byte where the token starts in the text.
    offset: usize,
    /// The end is the byte where the token ends in the text.
    end: usize,
}

/// Matches `/\s/` of Ruby, which is ASCII only.
const SPACE: &str = r"[ \t\r\n\x0B\x0C]";

/// Matches `/\S/` of Ruby.
const NON_SPACE: &str = r"[^ \t\r\n\x0B\x0C]";

fn anchored(pattern: &str) -> Regex {
    crate::extract::compile_regex(&format!(r"(?m)\A(?:{pattern})"))
}

static SPACES_RE: LazyLock<Regex> = LazyLock::new(|| anchored(" +"));
static NEWLINE_RE: LazyLock<Regex> = LazyLock::new(|| anchored(r"\r?\n"));
static HEADER_RE: LazyLock<Regex> = LazyLock::new(|| anchored(&format!("(=+)({SPACE}*)")));
static HEADER_BREAK_RE: LazyLock<Regex> = LazyLock::new(|| crate::extract::compile_regex(r"(?m)^\r?\n"));
static ANY_RE: LazyLock<Regex> = LazyLock::new(|| anchored(".*"));
static RULE_RE: LazyLock<Regex> = LazyLock::new(|| anchored(r"(-{3,}) *\r?$"));
static BULLET_RE: LazyLock<Regex> = LazyLock::new(|| anchored(&format!(r"([*-]) +({NON_SPACE})")));
static ALPHA_RE: LazyLock<Regex> = LazyLock::new(|| anchored(&format!(r"([a-zA-Z]|[0-9]+)\. +({NON_SPACE})")));
static LABEL_RE: LazyLock<Regex> = LazyLock::new(|| anchored(r"\[(.*?)\]( +|\r?$)"));
static NOTE_RE: LazyLock<Regex> = LazyLock::new(|| anchored(r"(.*?)::( +|\r?$)"));
static QUOTE_RE: LazyLock<Regex> = LazyLock::new(|| anchored(r">>> *([A-Za-z0-9_]+)?$"));
static TEXT_RE: LazyLock<Regex> = LazyLock::new(|| anchored(r"(.*?)(  )?\r?$"));

/// This struct is `MyStringScanner` with the tokens that `tokenize` collects.
struct Scanner<'a> {
    input: &'a str,
    pos: usize,
    column: usize,
    tokens: Vec<Token>,
}

impl<'a> Scanner<'a> {
    fn new(input: &'a str) -> Self {
        Self { input, pos: 0, column: 0, tokens: Vec::new() }
    }

    /// Scans `re` at the position, as `MyStringScanner#scan` does, and returns the captures of the match.
    fn scan(&mut self, re: &Regex) -> Option<regex::Captures<'a>> {
        let input: &'a str = self.input;
        let caps = re.captures(&input[self.pos..])?;
        let whole = caps.get(0).map_or("", |m| m.as_str());
        self.pos += whole.len();
        self.column += whole.chars().count();
        Some(caps)
    }

    /// Moves back over `text`, as `MyStringScanner#unscan` does.
    fn unscan(&mut self, text: &str) {
        self.pos -= text.len();
        self.column -= text.chars().count();
    }

    fn push(&mut self, kind: Kind, column: usize, offset: usize) {
        self.tokens.push(Token { kind, column, offset, end: self.pos });
    }

    /// Reads the token that opens with `=`, which is a heading marker and then its text.
    fn header(&mut self, column: usize, offset: usize) -> bool {
        let Some(caps) = self.scan(&HEADER_RE) else {
            return false;
        };
        let space = caps.get(2).map_or("", |m| m.as_str());
        self.push(Kind::Header, column, offset);
        if HEADER_BREAK_RE.is_match(space) {
            self.unscan(space);
        } else {
            let (text_column, text_offset) = (self.column, self.pos);
            self.scan(&ANY_RE);
            self.push(Kind::Text, text_column, text_offset);
        }
        true
    }

    /// Reads the token of a list item that opens with a marker and then text, which the text keeps.
    fn marker(&mut self, re: &Regex, kind: impl FnOnce(&str) -> Kind, column: usize, offset: usize) -> bool {
        let Some(caps) = self.scan(re) else {
            return false;
        };
        let label = caps.get(1).map_or("", |m| m.as_str());
        let first = caps.get(2).map_or("", |m| m.as_str());
        self.unscan(first);
        self.push(kind(label), column, offset);
        true
    }

    /// Reads the tokens of a line that no other rule takes, and of a line that ends with two spaces.
    fn text(&mut self, column: usize, offset: usize) {
        let caps = self.scan(&TEXT_RE);
        self.push(Kind::Text, column, offset);
        if let Some(caps) = caps
            && caps.get(2).is_some()
        {
            let width = caps.get(1).map_or(0, |m| m.as_str().chars().count());
            let width_bytes = caps.get(1).map_or(0, |m| m.as_str().len());
            self.push(Kind::Break, column + width, offset + width_bytes);
        }
    }

    /// Reads one token, as one step of the loop of `tokenize` does.
    fn step(&mut self) {
        let (column, offset) = (self.column, self.pos);
        if self.scan(&SPACES_RE).is_some() {
            return;
        }
        if self.scan(&NEWLINE_RE).is_some() {
            self.push(Kind::Newline, column, offset);
            self.column = 0;
            return;
        }
        if self.header(column, offset) {
            return;
        }
        if self.scan(&RULE_RE).is_some() {
            self.push(Kind::Rule, column, offset);
            return;
        }
        if self.marker(&BULLET_RE, |_| Kind::Bullet, column, offset)
            || self.marker(&ALPHA_RE, alpha_kind, column, offset)
        {
            return;
        }
        if self.scan(&LABEL_RE).is_some() {
            self.push(Kind::Label, column, offset);
        } else if self.scan(&NOTE_RE).is_some() {
            self.push(Kind::Note, column, offset);
        } else if let Some(caps) = self.scan(&QUOTE_RE) {
            if let Some(word) = caps.get(1) {
                self.unscan(word.as_str());
            }
            self.push(Kind::Blockquote, column, offset);
        } else {
            self.text(column, offset);
        }
    }
}

/// Gives the kind of the item `1.`, `a.` or `A.`, as `tokenize` does.
fn alpha_kind(label: &str) -> Kind {
    match label.chars().next() {
        Some('a'..='z') => Kind::Lalpha,
        Some('A'..='Z') => Kind::Ualpha,
        _ => Kind::Number,
    }
}

/// Turns `input` into tokens, as `tokenize` does.
fn tokenize(input: &str) -> Vec<Token> {
    let mut scanner = Scanner::new(input);
    while scanner.pos < input.len() {
        let before = scanner.pos;
        scanner.step();
        if scanner.pos == before {
            break;
        }
    }
    scanner.tokens
}

/// This enum is the answer of `build_list` to a label that has no text on its line.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Empty {
    No,
    Yes,
    Continue,
}

/// This struct holds the state of the parse and the marks of the lines.
struct Parser {
    tokens: Vec<Token>,
    next: usize,
    current: Option<Token>,
    /// The offset of the start of each line of the text.
    starts: Vec<usize>,
    marks: Vec<Option<Mark>>,
}

/// This type is the error `ParseError` of the parser, after which the parse stops.
type Parse = Result<(), ()>;

impl Parser {
    fn line_of(&self, offset: usize) -> usize {
        self.starts.partition_point(|&start| start <= offset).saturating_sub(1)
    }

    fn mark(&mut self, token: Token, mark: Mark) {
        let line = self.line_of(token.offset);
        if let Some(slot) = self.marks.get_mut(line) {
            *slot = Some(mark);
        }
    }

    fn peek(&self) -> Option<Token> {
        self.tokens.get(self.next).copied()
    }

    fn get(&mut self) -> Option<Token> {
        self.current = self.peek();
        if self.current.is_some() {
            self.next += 1;
        }
        self.current
    }

    fn unget(&mut self) {
        if self.current.take().is_some() {
            self.next -= 1;
        }
    }

    /// Skips the next token when it is `kind`, and raises the error of `skip` when it is another one and `error`.
    fn skip(&mut self, kind: Kind, error: bool) -> Result<bool, ()> {
        let Some(token) = self.get() else {
            return Ok(false);
        };
        if token.kind == kind {
            return Ok(true);
        }
        self.unget();
        if error { Err(()) } else { Ok(false) }
    }

    /// This method follows `parse`, and reads the blocks whose tokens start in the column `indent` or right of it.
    fn parse(&mut self, indent: usize) -> Parse {
        while self.next < self.tokens.len() {
            let Some(token) = self.get() else {
                break;
            };
            if matches!(token.kind, Kind::Break | Kind::Newline) {
                self.skip(Kind::Newline, false)?;
                continue;
            }
            if token.column < indent {
                self.unget();
                break;
            }
            if token.column > indent {
                self.unget();
                self.build_verbatim(indent);
                continue;
            }
            match token.kind {
                Kind::Header => self.build_heading(token)?,
                Kind::Rule => {
                    self.mark(token, Mark::Syntax);
                    self.skip(Kind::Newline, true)?;
                }
                Kind::Text => {
                    self.unget();
                    self.build_paragraph(indent)?;
                }
                Kind::Blockquote => {
                    self.mark(token, Mark::Syntax);
                    while self.get().is_some_and(|skipped| skipped.kind != Kind::Newline) {}
                    let column = self.peek().map_or(0, |next| next.column);
                    self.parse(column)?;
                }
                kind if kind.is_list() => {
                    self.unget();
                    self.build_list(indent)?;
                }
                _ => return Err(()),
            }
        }
        Ok(())
    }

    /// This method follows `build_heading`, where the `Heading` takes the text that follows its marker.
    fn build_heading(&mut self, header: Token) -> Parse {
        match self.get() {
            Some(text) if text.kind == Kind::Text => {
                self.skip(Kind::Newline, true)?;
                let (header_line, text_line) = (self.line_of(header.offset), self.line_of(text.offset));
                if header_line == text_line {
                    let start = text.offset - self.starts[text_line];
                    self.mark(text, Mark::Heading(start));
                } else {
                    self.mark(header, Mark::Syntax);
                }
            }
            _ => {
                self.unget();
                self.mark(header, Mark::Syntax);
            }
        }
        Ok(())
    }

    /// This method follows `build_paragraph`, where the lines that start in the column `margin` join one paragraph.
    fn build_paragraph(&mut self, margin: usize) -> Parse {
        while let Some(token) = self.get() {
            if token.kind == Kind::Text && token.column == margin {
                if self.peek().is_some_and(|next| next.kind == Kind::Break) {
                    break;
                }
                self.skip(Kind::Newline, true)?;
            } else {
                self.unget();
                break;
            }
        }
        Ok(())
    }

    /// This method follows `build_verbatim`, where the tokens right of the column `margin` make one block.
    fn build_verbatim(&mut self, margin: usize) {
        while let Some(token) = self.get() {
            if token.kind == Kind::Newline {
                continue;
            }
            if token.column <= margin {
                self.unget();
                break;
            }
            self.mark(token, Mark::Verbatim);
        }
    }

    /// This method follows `build_list`, where the list items in the column `margin` make one list.
    fn build_list(&mut self, margin: usize) -> Parse {
        let mut list_type: Option<Kind> = None;
        while let Some(token) = self.get() {
            if !token.kind.is_list() || token.column < margin || list_type.is_some_and(|kind| kind != token.kind) {
                self.unget();
                break;
            }
            list_type = Some(token.kind);
            if matches!(token.kind, Kind::Note | Kind::Label) {
                let line = self.line_of(token.offset);
                self.mark(token, Mark::Label(token.end - self.starts[line]));
            }
            let mut column = self.peek().map(|next| next.column);
            if matches!(token.kind, Kind::Note | Kind::Label)
                && self.peek().is_some_and(|next| next.kind == Kind::Newline)
            {
                // The description is not on the line of the label, so the parse skips the blank lines below it.
                while self.peek().is_some_and(|next| next.kind == Kind::Newline) {
                    self.get();
                }
                column = self.peek().map(|next| next.column);
                match self.empty_label(token.kind, margin) {
                    Empty::Continue => continue,
                    Empty::Yes => break,
                    Empty::No => {}
                }
            }
            self.parse(column.unwrap_or(0))?;
        }
        Ok(())
    }

    /// Tells whether the label that `build_list` has read has no description, from the token after its blank lines.
    fn empty_label(&self, kind: Kind, margin: usize) -> Empty {
        let Some(next) = self.peek() else {
            return Empty::Yes;
        };
        match next.column.cmp(&margin) {
            Ordering::Less => Empty::Yes,
            Ordering::Equal if next.kind == kind => Empty::Continue,
            Ordering::Equal if next.kind.is_list() => Empty::Yes,
            Ordering::Equal | Ordering::Greater => Empty::No,
        }
    }
}

/// Parses the lines of `text` as `RDoc` markup, and returns the mark of each line that the parser marks.
/// A line with no mark is text, a paragraph or the text of a list item.
pub(super) fn marks(lines: &[&str]) -> Vec<Option<Mark>> {
    let text = lines.join("\n");
    let mut starts = Vec::with_capacity(lines.len());
    let mut offset = 0;
    for line in lines {
        starts.push(offset);
        offset += line.len() + 1;
    }
    let mut parser = Parser { tokens: tokenize(&text), next: 0, current: None, starts, marks: vec![None; lines.len()] };
    // An error of the parse stops it, and the lines after the error keep no mark.
    let _ = parser.parse(0);
    parser.marks
}

#[cfg(test)]
mod tests {
    use super::*;

    const CODE: Option<Mark> = Some(Mark::Verbatim);
    const SYNTAX: Option<Mark> = Some(Mark::Syntax);

    // The expected marks follow the structures that `RDoc::Markup::Parser.parse` of rdoc 6.6.3.1 gives.
    // A `para` has no mark, and a `verb` holds the lines marked `CODE`.
    // A `rule` or a `bloc` is syntax.

    #[test]
    fn a_line_right_of_the_margin_is_verbatim_after_a_paragraph_line() {
        // `[doc: [para: "a"], [verb: "b\n", "  c\n"], [para: "d"]]`
        assert_eq!(marks(&["a", "  b", "    c", "d"]), [None, CODE, CODE, None]);
        // `[doc: [para: "a"], blankline, [verb: "b\n"], [para: "c"]]`
        assert_eq!(marks(&["a", "", "  b", "", "c"]), [None, None, CODE, None, None]);
    }

    #[test]
    fn a_list_item_sets_the_margin_of_its_text() {
        // `[list: BULLET [item: [para: "a ", "b"], [verb: "c\n"]], [item: [para: "d"]]]`
        assert_eq!(marks(&["* a", "  b", "    c", "* d"]), [None, None, CODE, None]);
        // `[item: [para: "three"], [verb: "code"]]`
        assert_eq!(marks(&["1. one", "2. two", "   more", "3. three", "    code"]), [None, None, None, None, CODE]);
        // The text of `*  a` starts in column 3.
        assert_eq!(marks(&["*  a", "    b"]), [None, CODE]);
    }

    #[test]
    fn a_label_has_its_description_on_the_next_line() {
        // `[list: LABEL [item: ["x"]; [para: "desc"]], [item: ["y"]; ]]`
        assert_eq!(marks(&["[x]", "  desc", "[y]"]), [Some(Mark::Label(3)), None, Some(Mark::Label(3))]);
        // `[list: NOTE [item: ["x"]; [para: "desc"]]]`
        assert_eq!(marks(&["x::", "  desc"]), [Some(Mark::Label(3)), None]);
        // The description can follow the label on its line.
        assert_eq!(marks(&["[x] desc"]), [Some(Mark::Label(4))]);
    }

    #[test]
    fn a_rule_and_a_block_quote_are_syntax() {
        // `[doc: [rule:1], [para: "text"]]`
        assert_eq!(marks(&["---", "text"]), [SYNTAX, None]);
        // `[doc: [bloc: [para: "quote"]], [para: "after"]]`
        assert_eq!(marks(&[">>>", "  quote", "after"]), [SYNTAX, None, None]);
    }

    #[test]
    fn a_heading_takes_its_text_and_may_take_the_next_line() {
        // `[doc: [head: 1 "text"]]` for `= text`.
        assert_eq!(marks(&["= text"]), [Some(Mark::Heading(2))]);
        // The whitespace after `=` holds the newline, so the heading of `= \ntext` is `text`.
        assert_eq!(marks(&["= ", "text"]), [SYNTAX, None]);
        // `[doc: [head: 1 ""], blankline, [para: "text"]]`
        assert_eq!(marks(&["=", "text"]), [SYNTAX, None]);
    }

    #[test]
    fn two_spaces_at_the_end_of_a_line_break_the_paragraph() {
        // `[doc: [para: "para"], blankline, [para: "next"]]`
        assert_eq!(marks(&["para  ", "  next"]), [None, CODE]);
        assert_eq!(marks(&["para  ", "next"]), [None, None]);
    }

    #[test]
    fn a_tab_is_text_and_a_fence_is_text() {
        // `tokenize` skips spaces only, and has no rule for a fence.
        assert_eq!(marks(&["\ta", "```", "b", "```"]), [None, None, None, None]);
    }
}
