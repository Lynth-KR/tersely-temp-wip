// SPDX-License-Identifier: MIT AND Apache-2.0 WITH Swift-exception
//! This module reads Swift markup doc comments (`///` and `/** */`) as `DocC` reads them.
//!
//! `source_text` gives the lines as `DocC` receives them.
//! The compiler cuts the markers, and `DocC` takes off the indent.
//! `DocC` parses the lines of the comment with `BlockDirectiveParser` of swift-markdown.
//! It extracts the callouts and the parameters with `TaggedListItemExtractor` of swift-docc.
//! The parser splits the lines into runs of Markdown, block directives (`@Name { }`) and Doxygen commands.
//! The rows of a run take their roles from `cmark.rs`, and the heads of the callouts come from the event tree.
//!
//! This file ports code of Swift, swift-markdown and swift-docc (Apache License 2.0), and Tersely changed it.

use std::collections::{BTreeMap, HashMap};
use std::ops::Range;

use pulldown_cmark::{Event, Parser, Tag, TagEnd};

use crate::comments::doc_formats::cmark::{Tool, read_body};
use crate::comments::doc_formats::commonmark::indent_of;
use crate::comments::doc_formats::{DocFormat, DocStyle, Edited, Role, Row};
use crate::comments::extract::{Comment, Language};
use crate::document::places_of;
use crate::text::Tags;

/// These are the lowercased raw values of `Aside.Kind.allCases` in `Aside.swift` of swift-markdown.
const ASIDE_KINDS: &[&str] = &[
    "note",
    "tip",
    "important",
    "experiment",
    "warning",
    "attention",
    "author",
    "authors",
    "bug",
    "complexity",
    "copyright",
    "date",
    "invariant",
    "mutatingvariant",
    "nonmutatingvariant",
    "postcondition",
    "precondition",
    "remark",
    "requires",
    "since",
    "todo",
    "version",
    "throws",
    "seealso",
];

/// This is `simpleListItemTags` in `ListItemExtractor.swift` of swift-docc, with "returns" among them.
const SIMPLE_TAGS: &[&str] = &[
    "attention",
    "author",
    "authors",
    "bug",
    "complexity",
    "copyright",
    "date",
    "experiment",
    "important",
    "invariant",
    "localizationkey",
    "mutatingvariant",
    "nonmutatingvariant",
    "note",
    "postcondition",
    "precondition",
    "remark",
    "remarks",
    "returns",
    "throws",
    "requires",
    "seealso",
    "since",
    "tag",
    "todo",
    "version",
    "warning",
    "keyword",
    "recommended",
    "recommendedover",
];

/// The kinds of a list item that `TaggedListItemExtractor` takes out of the list.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Callout {
    /// The item is a single field, such as `- Returns:` or `- Parameter x:`.
    Field,
    /// The item holds a list of fields, such as `- Parameters:`.
    Outline,
}

/// Returns what `TaggedListItemExtractor` makes of a list item whose tag text is `raw`.
/// `visitDocument` takes the aside kinds first.
/// `visitListItem` then reads `ExtractedTag.KnownTag.init`.
fn callout_of(raw: &str) -> Option<Callout> {
    let lower = raw.to_lowercase();
    if ASIDE_KINDS.contains(&lower.as_str()) {
        return Some(Callout::Field);
    }
    let split = raw.find(char::is_whitespace).unwrap_or(raw.len());
    let first = raw[..split].to_lowercase();
    let named = !raw[split..].trim_start().is_empty();
    match first.as_str() {
        "returns" | "httpbody" => Some(Callout::Field),
        "parameter" | "dictionarykey" | "possiblevalue" | "httpresponse" | "httpparameter" | "httpbodyparameter"
            if named =>
        {
            Some(Callout::Field)
        }
        "parameters" | "dictionarykeys" | "possiblevalues" | "httpresponses" | "httpparameters"
        | "httpbodyparameters" => Some(Callout::Outline),
        // `visitListItem` returns a `throws` item unchanged: `visitDocument` has taken the exact `Throws` already.
        "throws" => None,
        _ if SIMPLE_TAGS.contains(&lower.as_str()) => Some(Callout::Field),
        _ => None,
    }
}

/// The text of the first `Text` node of a paragraph, and where the node lies in the source.
struct Lead {
    literal: String,
    start: usize,
    end: usize,
}

/// The events of one parse, with their source ranges.
type Events<'a> = Vec<(Event<'a>, Range<usize>)>;

/// Returns the indexes of the events that are direct children of the container that starts at `start`.
fn children_of(events: &Events, start: usize) -> Vec<usize> {
    let mut found = Vec::new();
    let mut depth = 0;
    for (index, (event, _)) in events.iter().enumerate().skip(start + 1) {
        match event {
            Event::Start(_) => {
                if depth == 0 {
                    found.push(index);
                }
                depth += 1;
            }
            Event::End(_) if depth == 0 => break,
            Event::End(_) => depth -= 1,
            _ if depth == 0 => found.push(index),
            _ => {}
        }
    }
    found
}

/// Returns the first `Text` node that starts at event `first`.
/// cmark-gfm joins adjacent text nodes in `cmark_parser_finish` (`cmark_consolidate_text_nodes`), so `my_name` is one.
fn lead_at(events: &Events, first: usize) -> Option<Lead> {
    let mut lead: Option<Lead> = None;
    for (event, range) in &events[first..] {
        let Event::Text(text) = event else { break };
        let lead = lead.get_or_insert(Lead { literal: String::new(), start: range.start, end: range.end });
        lead.literal.push_str(text);
        lead.end = range.end;
    }
    lead
}

/// Returns the lead of the first paragraph of the container that starts at `start`.
/// `extractTag` and `parseAsideTag` take the first `Text` of the first `Paragraph`.
/// A tight list item has no `Paragraph` event, and a task list item opens with its marker.
fn first_lead(events: &Events, start: usize) -> Option<Lead> {
    let mut children =
        children_of(events, start).into_iter().skip_while(|&at| matches!(events[at].0, Event::TaskListMarker(_)));
    let first = children.next()?;
    match events[first].0 {
        Event::Start(Tag::Paragraph) => lead_at(events, first + 1),
        Event::Text(_) => lead_at(events, first),
        _ => None,
    }
}

/// Returns the text before the first colon of `lead`, and the byte after the colon in `source`.
/// The name has no left trim, as `splitNameAndContent` and `parseAsideTag` cut it.
fn split_tag<'a>(lead: &'a Lead, source: &str) -> Option<(&'a str, usize)> {
    let colon = lead.literal.find(':')?;
    let start = lead.literal[..=colon].find(|ch| ch != ' ').unwrap_or(0);
    let colon_at = lead.start + source[lead.start..lead.end].find(':')?;
    Some((&lead.literal[start..colon], colon_at + 1))
}

/// Returns the byte where the text of a tag starts: `from` and the blanks that follow it, up to `limit`.
fn after_blanks(source: &str, from: usize, limit: usize, tabs: bool) -> usize {
    let blank = |ch: u8| ch == b' ' || (tabs && ch == b'\t');
    from + source.as_bytes()[from..limit].iter().take_while(|&&ch| blank(ch)).count()
}

/// Where the prose of the rows starts, as `(row number, byte in the row)`.
struct Heads {
    /// This is the end of the head of a callout or of an aside.
    ends: HashMap<usize, usize>,
    /// This is the start of the text of a row of a block quote, after the `>` that leads it.
    cuts: HashMap<usize, usize>,
}

/// Returns the heads of the callouts of the lines.
/// `root` tells that the lines are children of the document: `visitListItem` reads only a list item whose list is.
fn heads_of(rows: &[Row], root: bool) -> Heads {
    let text = rows.iter().map(|row| row.text.as_str()).collect::<Vec<_>>().join("\n");
    let mut starts = Vec::with_capacity(rows.len());
    let mut offset = 0;
    for row in rows {
        starts.push(offset);
        offset += row.text.len() + 1;
    }
    let events: Events = Parser::new_ext(&text, Tool::Swift.options()).into_offset_iter().collect();
    let (mut ends, mut cuts) = (HashMap::new(), HashMap::new());
    let row_of = |at: usize| starts.partition_point(|&start| start <= at).saturating_sub(1);
    let mut put = |end: usize| {
        let index = row_of(end);
        ends.entry(rows[index].number).or_insert(end - starts[index]);
    };
    let mut quotes = 0;
    // Each entry tells whether the container is a list of the document.
    let mut stack: Vec<bool> = Vec::new();
    for (at, (event, range)) in events.iter().enumerate() {
        // The first content of a row in a block quote ends the `>` markers: the markers are no prose.
        if quotes > 0 && !matches!(event, Event::Start(Tag::BlockQuote(_)) | Event::End(_) | Event::SoftBreak) {
            let index = row_of(range.start);
            // A lazy continuation line has no marker, and the indent of its text stays.
            if rows[index].text.trim_start().starts_with('>') {
                cuts.entry(rows[index].number).or_insert(range.start - starts[index]);
            }
        }
        match event {
            Event::Start(tag) => {
                let top_list = matches!(tag, Tag::List(None)) && stack.is_empty();
                let item_of_top = matches!(tag, Tag::Item) && stack.last() == Some(&true);
                if item_of_top && root {
                    visit_item(&events, at, &text, &mut put);
                }
                if matches!(tag, Tag::BlockQuote(_)) {
                    quotes += 1;
                    visit_quote(&events, at, &text, &mut put);
                }
                stack.push(top_list);
            }
            Event::End(end) => {
                if matches!(end, TagEnd::BlockQuote(_)) {
                    quotes -= 1;
                }
                stack.pop();
            }
            _ => {}
        }
    }
    Heads { ends, cuts }
}

/// Reads a block quote as `Aside.init(_:)` and `parseAsideTag` do: any text before the first colon is its kind.
fn visit_quote(events: &Events, quote: usize, source: &str, put: &mut impl FnMut(usize)) {
    let Some(&paragraph) = children_of(events, quote).first() else { return };
    if !matches!(events[paragraph].0, Event::Start(Tag::Paragraph)) {
        return;
    }
    let Some(lead) = lead_at(events, paragraph + 1) else { return };
    if let Some((_, after)) = split_tag(&lead, source) {
        put(after_blanks(source, after, lead.end, true));
    }
}

/// Reads a list item of the document as `TaggedListItemExtractor` does.
fn visit_item(events: &Events, item: usize, source: &str, put: &mut impl FnMut(usize)) {
    let Some(lead) = first_lead(events, item) else { return };
    let Some((name, after)) = split_tag(&lead, source) else { return };
    if name.is_empty() {
        return;
    }
    let Some(callout) = callout_of(name) else { return };
    // The aside kinds leave `parseAsideTag` to cut the text, and it drops tabs too.
    let aside = ASIDE_KINDS.contains(&name.to_lowercase().as_str());
    put(after_blanks(source, after, lead.end, aside));
    if callout != Callout::Outline {
        return;
    }
    // `extractInnerTagOutline` reads the items of each bullet list that is a child of the item.
    for list in children_of(events, item) {
        if !matches!(events[list].0, Event::Start(Tag::List(None))) {
            continue;
        }
        for inner in children_of(events, list) {
            let Some(lead) = first_lead(events, inner) else { continue };
            let Some((name, after)) = split_tag(&lead, source) else { continue };
            if !name.is_empty() {
                put(after_blanks(source, after, lead.end, false));
            }
        }
    }
}

/// A part of the lines that `BlockDirectiveParser` hands to a different step.
enum Unit {
    /// The line is the syntax of a block directive: its opening, its arguments or its closing brace.
    Syntax(usize),
    /// The lines are a run that cmark parses.
    /// `root` tells that the document is its parent, and `adjust` is the indent that the parser takes off each line.
    Run { first: usize, last: usize, root: bool, adjust: usize },
    /// The lines are a Doxygen command.
    /// The head ends at byte `rest` of the first line.
    Command { first: usize, last: usize, rest: usize, adjust: usize },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    ArgumentsStart,
    ArgumentsText,
    ArgumentsEnd,
    ContentsStart,
    Contents,
    Done,
}

/// This is `PendingBlockDirective` in `BlockDirectiveParser.swift`.
#[derive(Clone)]
struct Directive {
    at: usize,
    inner: Option<usize>,
    state: State,
}

/// Returns `text` without the spaces and tabs that lead it.
fn without_blanks(text: &str) -> &str {
    text.trim_start_matches([' ', '\t'])
}

impl Directive {
    fn adjust(&self) -> usize {
        self.inner.unwrap_or(self.at)
    }

    fn awaiting(&self) -> bool {
        self.state == State::Contents
    }

    /// Follows `accept` of `PendingBlockDirective`.
    fn accept(&mut self, line: &str) -> bool {
        match self.state {
            State::ArgumentsStart => {
                if let Some(rest) = without_blanks(line).strip_prefix('(') {
                    self.state = State::ArgumentsText;
                    self.arguments_text(rest);
                    true
                } else {
                    self.state = State::ContentsStart;
                    self.contents_start(line)
                }
            }
            State::ArgumentsText => self.arguments_text(line),
            State::ArgumentsEnd => self.arguments_end(line),
            State::ContentsStart => self.contents_start(line),
            State::Contents => self.contents_end(line),
            State::Done => false,
        }
    }

    /// Follows `parseArgumentsText`.
    /// The text runs to the first `)` that no backslash or quote hides.
    fn arguments_text(&mut self, line: &str) -> bool {
        let (mut end, mut escaped, mut quoted) = (0, false, false);
        for (at, ch) in line.char_indices() {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if quoted {
                quoted = ch != '"';
            } else if ch == '"' {
                quoted = true;
            } else if ch == ')' {
                break;
            }
            end = at + ch.len_utf8();
        }
        let mut accepted = end > 0;
        if line[end..].starts_with(')') {
            self.state = State::ArgumentsEnd;
            accepted = self.arguments_end(&line[end..]);
        }
        accepted
    }

    fn arguments_end(&mut self, line: &str) -> bool {
        let Some(rest) = without_blanks(line).strip_prefix(')') else { return false };
        self.state = State::ContentsStart;
        self.contents_start(rest);
        true
    }

    fn contents_start(&mut self, line: &str) -> bool {
        let Some(rest) = without_blanks(line).strip_prefix('{') else { return false };
        self.state = State::Contents;
        self.contents_end(rest);
        true
    }

    /// Follows `parseContentsEnd`.
    /// A line that ends in `}` closes the directive, but the line is no syntax.
    fn contents_end(&mut self, line: &str) -> bool {
        let text = without_blanks(line);
        if text.starts_with('}') {
            self.state = State::Done;
            return true;
        }
        if text.trim_end_matches([' ', '\t']).ends_with('}') {
            self.state = State::Done;
        }
        false
    }
}

/// This is the Doxygen command that `PendingDoxygenCommand` holds.
#[derive(Clone)]
struct Command {
    first: usize,
    rest: usize,
    at: usize,
    inner: Option<usize>,
    last: usize,
}

#[derive(Clone)]
enum Frame {
    Run { first: usize, last: usize, fence: bool },
    Directive(Directive),
    Command(Command),
}

/// Counts the columns of the blanks that lead `text`.
/// A tab ends on the next multiple of four, as in `TrimmedLine`.
fn indent_columns(text: &str) -> usize {
    let mut columns = 0;
    for ch in text.chars() {
        match ch {
            ' ' => columns += 1,
            '\t' => columns = (columns + 4) & !3,
            _ => break,
        }
    }
    columns
}

fn is_blank(text: &str) -> bool {
    without_blanks(text).is_empty()
}

/// Follows `isProbablyCodeFence`.
fn is_fence(text: &str) -> bool {
    let text = without_blanks(text);
    text.starts_with("```") || text.starts_with("~~~")
}

/// This is `ParseContainerStack` of `BlockDirectiveParser.swift`, which sorts the lines into units.
struct Splitter<'a> {
    rows: &'a [Row],
    stack: Vec<Frame>,
    units: Vec<Unit>,
}

impl Splitter<'_> {
    fn adjust_under(&self) -> usize {
        match self.stack.last() {
            Some(Frame::Directive(directive)) => directive.adjust(),
            _ => 0,
        }
    }

    /// Follows `isCodeFenceOrIndentedCodeBlock`.
    /// A line four columns past the indent of its container is code.
    fn is_code(&self, text: &str) -> bool {
        let (adjust, fenced) = match self.stack.last() {
            None => (0, false),
            Some(Frame::Run { fence, .. }) => {
                let parent = self.stack.len().checked_sub(2).and_then(|at| self.stack.get(at));
                (if let Some(Frame::Directive(directive)) = parent { directive.adjust() } else { 0 }, *fence)
            }
            Some(Frame::Directive(directive)) => (directive.adjust(), false),
            Some(Frame::Command(command)) => (command.inner.unwrap_or(command.at), false),
        };
        indent_columns(text).saturating_sub(adjust) >= 4 || is_fence(text) || fenced
    }

    fn close_top(&mut self) {
        let Some(frame) = self.stack.pop() else { return };
        let adjust = self.adjust_under();
        match frame {
            Frame::Run { first, last, .. } => {
                self.units.push(Unit::Run { first, last, root: self.stack.is_empty(), adjust });
            }
            Frame::Command(command) => self.units.push(Unit::Command {
                first: command.first,
                last: command.last,
                rest: command.rest,
                adjust: command.inner.unwrap_or(command.at),
            }),
            Frame::Directive(_) => {}
        }
    }

    fn in_contents(&self) -> bool {
        self.stack.iter().any(|frame| matches!(frame, Frame::Directive(directive) if directive.awaiting()))
    }

    /// Follows `parseDoxygenCommandOpening`.
    /// It returns the byte where the text of the command starts.
    fn command_opening(&self, text: &str) -> Option<usize> {
        let fenced = matches!(self.stack.last(), Some(Frame::Run { fence: true, .. }));
        if self.in_contents() || fenced || self.is_code(text) {
            return None;
        }
        let indent = text.len() - without_blanks(text).len();
        let signs = text[indent..].len() - text[indent..].trim_start_matches(['@', '\\']).len();
        let after = &text[indent + signs..];
        let name = after.find(char::is_whitespace).unwrap_or(after.len());
        if signs == 0 || name == 0 {
            return None;
        }
        let mut end = indent + signs + name;
        end = text.len() - without_blanks(&text[end..]).len();
        match after[..name].to_lowercase().as_str() {
            "discussion" | "note" | "brief" | "abstract" | "return" | "returns" | "result" => {}
            "param" => {
                let word = text[end..].find(char::is_whitespace).unwrap_or(text.len() - end);
                if word == 0 {
                    return None;
                }
                end += word;
                end = text.len() - without_blanks(&text[end..]).len();
            }
            _ => return None,
        }
        Some(end)
    }

    /// Follows `parseBlockDirectiveOpening`.
    /// A line opens a directive with `@` and a name.
    fn directive_opening(&self, text: &str) -> Option<Directive> {
        if self.is_code(text) {
            return None;
        }
        let rest = without_blanks(text).strip_prefix('@')?;
        let name = rest.find(['(', ')', ',', ':', '{', ' ', '\t']).unwrap_or(rest.len());
        if name == 0 {
            return None;
        }
        let mut directive = Directive { at: indent_columns(text), inner: None, state: State::ArgumentsStart };
        directive.accept(&rest[name..]);
        Some(directive)
    }

    /// Follows `updateIndentation`.
    /// The first line inside a container sets the indent of its content.
    fn update_indentation(&mut self, text: &str) {
        if is_blank(text) {
            return;
        }
        let columns = indent_columns(text);
        let last = self.stack.len().saturating_sub(1);
        let at = if matches!(self.stack.last(), Some(Frame::Directive(_))) { Some(last) } else { last.checked_sub(1) };
        if let Some(Frame::Directive(directive)) = at.and_then(|at| self.stack.get_mut(at))
            && directive.inner.is_none()
        {
            directive.inner = Some(columns);
        }
    }

    /// Follows `accept(_:)` of `ParseContainerStack`.
    fn accept(&mut self, index: usize) {
        let rows = self.rows;
        let text = rows[index].text.as_str();
        if is_blank(text) {
            match self.stack.last() {
                Some(Frame::Directive(directive))
                    if matches!(directive.state, State::ArgumentsStart | State::ContentsStart | State::Done) =>
                {
                    self.close_top();
                }
                Some(Frame::Command(_)) => self.close_top(),
                _ => {}
            }
        }
        if let Some(rest) = self.command_opening(text) {
            self.close_top();
            let at = text.len() - without_blanks(text).len();
            self.stack.push(Frame::Command(Command { first: index, rest, at, inner: None, last: index }));
            return;
        }
        self.update_indentation(text);
        if !self.is_code(text) && without_blanks(text).starts_with('}') {
            let open = self.stack.iter().rposition(|frame| matches!(frame, Frame::Directive(d) if d.awaiting()));
            while let Some(open) = open
                && self.stack.len() > open + 1
            {
                self.close_top();
            }
        }
        if let Some(directive) = self.directive_opening(text) {
            self.units.push(Unit::Syntax(index));
            match self.stack.last() {
                None => {}
                Some(Frame::Directive(parent)) if parent.awaiting() => {}
                Some(_) => self.close_top(),
            }
            let done = directive.state == State::Done;
            self.stack.push(Frame::Directive(directive));
            if done {
                self.close_top();
            }
            return;
        }
        let fence = is_fence(text);
        let fresh = Frame::Run { first: index, last: index, fence };
        match self.stack.last().cloned() {
            None => self.stack.push(fresh),
            Some(Frame::Run { first, fence: inside, .. }) => {
                if let Some(top) = self.stack.last_mut() {
                    *top = Frame::Run { first, last: index, fence: inside != fence };
                }
            }
            Some(Frame::Command(mut command)) => {
                command.last = index;
                if command.inner.is_none() && !is_blank(text) {
                    command.inner = Some(indent_columns(text));
                }
                if let Some(top) = self.stack.last_mut() {
                    *top = Frame::Command(command);
                }
            }
            Some(Frame::Directive(mut directive)) => {
                let can =
                    directive.state != State::Done && (directive.state == State::ArgumentsText || !self.is_code(text));
                if can && directive.accept(text) {
                    let done = directive.state == State::Done;
                    if let Some(top) = self.stack.last_mut() {
                        *top = Frame::Directive(directive);
                    }
                    self.units.push(Unit::Syntax(index));
                    if done {
                        self.close_top();
                    }
                } else {
                    if !directive.awaiting() {
                        self.close_top();
                    }
                    self.stack.push(fresh);
                }
            }
        }
    }
}

/// Splits the lines as `BlockDirectiveParser.parse` does in its first phase.
fn split(rows: &[Row]) -> Vec<Unit> {
    let mut splitter = Splitter { rows, stack: Vec::new(), units: Vec::new() };
    for index in 0..rows.len() {
        splitter.accept(index);
    }
    while !splitter.stack.is_empty() {
        splitter.close_top();
    }
    splitter.units
}

/// Returns how many leading spaces and tabs of `text` the parser takes off, at most `adjust`.
fn trim_of(text: &str, adjust: usize) -> usize {
    text.bytes().take_while(|&ch| ch == b' ' || ch == b'\t').count().min(adjust)
}

/// Gives the roles of one run of lines, which cmark parses after the parser took `trims` off the lines.
fn read_run(rows: &mut [Row], trims: &[usize], root: bool) {
    let mut work: Vec<Row> = rows.to_vec();
    for (row, &trim) in work.iter_mut().zip(trims) {
        row.trim_leading(trim);
    }
    let heads = heads_of(&work, root);
    read_body(&mut work, Tool::Swift, |row| {
        if let Some(&end) = heads.ends.get(&row.number) {
            row.head_at(end);
        } else if let Some(&cut) = heads.cuts.get(&row.number) {
            row.prose_at(cut);
        }
    });
    for ((row, done), &trim) in rows.iter_mut().zip(work).zip(trims) {
        if row.role.is_none() {
            // `read_body` saw the indent that the parser left, and the row keeps the indent that it had.
            row.role = done.role.or_else(|| (indent_of(&row.text) > 0).then_some(Role::Prose));
            row.start = if done.start > 0 { done.start + trim } else { 0 };
            row.begin = done.begin;
            row.tagged = done.tagged;
        }
    }
}

/// Marks the roles of the rows of a Swift doc comment: the syntax, the runs of Markdown, and the Doxygen commands.
fn read_swift(rows: &mut [Row]) {
    for unit in split(rows) {
        match unit {
            Unit::Syntax(index) => {
                if rows[index].role.is_none() {
                    rows[index].markup();
                }
            }
            Unit::Run { first, last, root, adjust } => {
                let slice = &mut rows[first..=last];
                let trims: Vec<usize> = slice.iter().map(|row| trim_of(&row.text, adjust)).collect();
                read_run(slice, &trims, root);
            }
            Unit::Command { first, last, rest, adjust } => {
                let slice = &mut rows[first..=last];
                let mut trims: Vec<usize> = slice.iter().map(|row| trim_of(&row.text, adjust)).collect();
                trims[0] = rest;
                read_run(slice, &trims, false);
                // The head of the command is syntax and its text is the first line of the children.
                if slice[0].role.is_none() || slice[0].role == Some(Role::Prose) {
                    slice[0].head_at(rest);
                }
            }
        }
    }
}

/// A part of a source line that holds the text of one line of the comment.
struct Part {
    index: usize,
    start: usize,
    end: usize,
}

/// Returns the parts of the lines of `///` comments.
/// `getLineList` in `lib/Markup/LineList.cpp` of the Swift compiler drops the three bytes of the marker.
fn line_parts(lines: &[&str]) -> Option<Vec<Part>> {
    lines
        .iter()
        .enumerate()
        .map(|(index, line)| {
            let lead = line.len() - line.trim_start().len();
            line[lead..].starts_with("///").then_some(Part { index, start: lead + 3, end: line.len() })
        })
        .collect()
}

/// Returns the bytes that `measureASCIIArt` skips at the start of a line of a block comment.
/// `indent` is the column of the opening `/**`, which the art repeats as spaces.
/// A line that ends the text has no newline.
fn ascii_art(text: &str, indent: usize, newline: bool) -> usize {
    let Some(rest) = text.strip_prefix(&" ".repeat(indent)) else { return 0 };
    if rest.starts_with(" * ") {
        indent + 3
    } else if newline && rest == " *" {
        indent + 2
    } else {
        0
    }
}

/// Returns the parts of the `/** */` comment that starts at the first of `lines`, as `getLineList` gives them.
/// The last part holds the line of the closing `*/`.
/// It returns `None` when `lines` do not open a comment.
/// It drops the markers, a first newline, and the art `" * "` of each line when the first line has it.
fn block_parts(lines: &[&str]) -> Option<Vec<Part>> {
    let open = lines.first()?.len() - lines.first()?.trim_start().len();
    if !lines[0][open..].starts_with("/**") {
        return None;
    }
    // The comment nests, and the closing `*/` has to end the last line, as in `lexer` of the compiler.
    let mut depth = 1;
    let mut end = None;
    'scan: for (index, line) in lines.iter().enumerate() {
        let bytes = line.as_bytes();
        let mut at = if index == 0 { open + 3 } else { 0 };
        while at < bytes.len() {
            match bytes.get(at..at + 2) {
                Some(b"/*") => {
                    depth += 1;
                    at += 2;
                }
                Some(b"*/") => {
                    depth -= 1;
                    if depth == 0 {
                        end = Some((index, at));
                        break 'scan;
                    }
                    at += 2;
                }
                _ => at += 1,
            }
        }
    }
    let (last, close) = end?;
    if !lines[last][close + 2..].trim().is_empty() {
        return None;
    }
    let mut parts: Vec<Part> = lines[..=last]
        .iter()
        .enumerate()
        .map(|(index, line)| Part {
            index,
            start: if index == 0 { open + 3 } else { 0 },
            end: if index == last { close } else { line.len() },
        })
        .collect();
    // A first newline goes with the marker, and it decides whether the lines carry art.
    if parts.len() > 1 && parts[0].start == parts[0].end {
        let first = parts.remove(0);
        let text = |part: &Part| &lines[part.index][part.start..part.end];
        if ascii_art(text(&parts[0]), open, true) > 0 {
            let count = parts.len();
            for (at, part) in parts.iter_mut().enumerate() {
                part.start += ascii_art(&lines[part.index][part.start..part.end], open, at + 1 < count);
            }
        }
        parts.insert(0, Part { index: first.index, start: first.end, end: first.end });
    }
    Some(parts)
}

/// Removes the least indent of the non-blank parts from each part.
/// This is `linesWithoutLeadingWhitespace` in `Sources/SwiftDocC/Model/DocumentationNode.swift`.
/// It changes nothing when a non-empty line has no indent.
fn unindent(lines: &[&str], parts: &mut [Part]) {
    let text = |part: &Part| &lines[part.index][part.start..part.end];
    if parts.iter().any(|part| text(part).chars().next().is_some_and(|ch| !ch.is_whitespace())) {
        return;
    }
    let least = parts
        .iter()
        .filter(|part| !text(part).trim().is_empty())
        .map(|part| text(part).chars().take_while(|ch| ch.is_whitespace()).count())
        .min();
    let Some(least) = least else { return };
    for part in parts {
        let line = &lines[part.index][part.start..part.end];
        let cut: usize = line.chars().take(least).map(char::len_utf8).sum();
        part.start += cut;
    }
}

pub(crate) struct SwiftDoc;

impl DocFormat for SwiftDoc {
    fn languages(&self) -> &'static [Language] {
        &[Language::Swift]
    }

    fn markers(&self) -> &'static [&'static str] {
        &["///", "/**"]
    }

    fn dedent(&self) -> bool {
        true
    }

    /// Reads the lines as the compiler hands them to `DocC`.
    /// `getLineList` cuts the markers, then `DocC` unindents.
    fn source_text(
        &self,
        lines: &[String],
        comments: &BTreeMap<usize, Comment>,
        block: &[usize],
    ) -> Option<Vec<Edited>> {
        if block.iter().any(|number| comments.get(number).is_none_or(|comment| comment.after_code.is_some())) {
            return None;
        }
        let source: Vec<&str> =
            block.iter().map(|&number| lines.get(number - 1).map(String::as_str)).collect::<Option<_>>()?;
        let (source, mut parts) = if comments.get(block.first()?)?.marker == "///" {
            let parts = line_parts(&source)?;
            (source, parts)
        } else {
            // The extractor omits a last line that holds only `*/`, and the comment still has it.
            let rest: Vec<&str> = lines.get(block[0] - 1..)?.iter().map(String::as_str).collect();
            let mut parts = block_parts(&rest)?;
            if parts.len() < block.len() {
                return None;
            }
            parts.truncate(block.len());
            (rest, parts)
        };
        unindent(&source, &mut parts);
        Some(
            parts
                .iter()
                .map(|part| {
                    let text = &source[part.index][part.start..part.end];
                    (text.to_string(), places_of(text, part.start))
                })
                .collect(),
        )
    }

    fn read(&self, rows: &mut [Row], _tags: &Tags, _style: DocStyle) {
        read_swift(rows);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::comments::classify::NotProseReason;
    use crate::comments::doc_formats::testing::{TestResult, prose_of, reasons_of};
    use crate::document::places_of;

    fn rows_of(texts: &[&str]) -> Vec<Row> {
        let mut rows: Vec<Row> = texts
            .iter()
            .enumerate()
            .map(|(number, text)| Row::new(number + 1, (*text).to_string(), places_of(text, 0), "///"))
            .collect();
        read_swift(&mut rows);
        rows
    }

    /// Returns the role of each row, and the text of its prose when it has a head.
    fn heads(texts: &[&str]) -> Vec<(Option<Role>, String)> {
        rows_of(texts)
            .iter()
            .map(|row| (row.role, if row.begin { row.text[row.start..].to_string() } else { String::new() }))
            .collect()
    }

    fn roles(texts: &[&str]) -> Vec<Option<Role>> {
        rows_of(texts).iter().map(|row| row.role).collect()
    }

    const MARKUP: Option<Role> = Some(Role::Markup);
    const PROSE: Option<Role> = Some(Role::Prose);
    const CODE: Option<Role> = Some(Role::Code);

    #[test]
    fn classifies_callouts_and_nested_parameters() {
        let rows = rows_of(&[
            "Fetches a page.",
            "",
            "- Parameter \u{03b1}: The value.",
            "- Parameters:",
            "  - version: The version.",
            "  - note: The note.",
            "    Over two lines.",
            "- Returns:",
            "  The page body.",
            "- Throws: An error.",
        ]);
        assert_eq!(rows[0].role, None);
        assert_eq!(rows[2].role, PROSE);
        assert_eq!(&rows[2].text[rows[2].start..], "The value.");
        assert!(rows[2].begin);
        assert!(rows[2].tagged);
        assert_eq!(rows[3].role, MARKUP);
        assert!(rows[3].tagged);
        assert_eq!(&rows[4].text[rows[4].start..], "The version.");
        assert_eq!(&rows[5].text[rows[5].start..], "The note.");
        assert_eq!(rows[6].role, PROSE);
        assert!(!rows[6].begin);
        assert_eq!(rows[7].role, MARKUP);
        assert_eq!(rows[8].role, PROSE);
        assert_eq!(&rows[9].text[rows[9].start..], "An error.");
    }

    #[test]
    fn fenced_code_and_an_item_that_is_no_callout_stay_as_they_are() {
        let found = roles(&["- Safety: Is not a callout.", "", "```swift", "f(1)", "```"]);
        assert_eq!(found, [None, None, CODE, CODE, CODE]);
    }

    #[test]
    fn every_tag_of_the_extractor_is_read() -> TestResult {
        // `simpleListItemTags` in `ListItemExtractor.swift` of swift-docc and the aside kinds of `Aside.swift`.
        for kind in ASIDE_KINDS.iter().chain(SIMPLE_TAGS) {
            let text = format!("/// Does a thing.\n///\n/// - {kind}: The text.\nfunc f() {{}}\n");
            assert_eq!(prose_of("a.swift", &text, &Tags::default())?, ["Does a thing.", "The text."], "{kind}");
        }
        Ok(())
    }

    #[test]
    fn a_word_that_no_tag_list_holds_makes_no_callout() {
        // `See` and `Return` are in no list: `isAFieldTag` and `KnownTag` know `seealso` and `returns` only.
        for text in ["- See: x", "- Return: x", "- Parameter: x", "- Safety: x", "- Throws an error: x"] {
            assert_eq!(roles(&[text]), [None], "{text}");
        }
    }

    #[test]
    fn the_first_word_decides_the_known_tags() {
        // `KnownTag.init` splits the tag text at its first whitespace, so the words after `Returns` are no matter.
        let found = heads(&["- Returns the page: The text.", "- Parameter x y: The text.", "- Parameters foo: bar"]);
        assert_eq!(found[0], (PROSE, "The text.".to_string()));
        assert_eq!(found[1], (PROSE, "The text.".to_string()));
        assert_eq!(found[2], (PROSE, "bar".to_string()));
        // An aside kind has to be the whole text before the colon, and `visitDocument` compares it as it stands.
        assert_eq!(roles(&["- Note : x", "- Note that: x"]), [None, None]);
    }

    #[test]
    fn the_first_text_node_has_to_hold_the_colon() {
        // `splitNameAndContent` reads the first `Text` node only, and `` `x` `` ends it.
        assert_eq!(roles(&["- Parameter `x`: The text."]), [None]);
        assert_eq!(roles(&["- **Note:** The text."]), [None]);
        // cmark-gfm joins the text nodes that an unmatched `_` splits, so the name is whole.
        assert_eq!(heads(&["- Parameter my_name: The text."])[0].1, "The text.");
        assert_eq!(heads(&["- Parameter my\\_name: The text."])[0].1, "The text.");
    }

    #[test]
    fn only_the_list_items_of_the_document_are_read() {
        // `visitListItem` reads an item whose list is a child of the document, and `visitDocument` a bullet list.
        assert_eq!(roles(&["1. Note: x"]), [None]);
        assert_eq!(roles(&["- Items:", "  - Note: x"]), [None, PROSE]);
        assert!(!rows_of(&["> - Note: x"])[0].begin);
        assert_eq!(roles(&["- A.", "", "  - Note: x"]), [None, None, PROSE]);
    }

    #[test]
    fn a_list_item_of_an_outline_needs_a_colon_and_a_bullet() {
        // `extractInnerTagOutline` reads the bullet lists under the item, and `extractTag` needs a colon.
        let found = heads(&["- Parameters:", "  - a: One.", "  - b has no colon", "  1. c: Three."]);
        assert_eq!(found[1], (PROSE, "One.".to_string()));
        assert_eq!(found[2].0, PROSE);
        assert!(!rows_of(&["- Parameters:", "  - a: One.", "  - b has no colon"])[2].begin);
        assert!(!rows_of(&["- Parameters:", "  1. c: Three."])[1].begin);
    }

    #[test]
    fn a_block_quote_aside_has_a_kind_before_its_colon() {
        // `parseAsideTag` in `Aside.swift` takes the text before the first colon, as any kind, and drops the blanks.
        let found = heads(&["> Note: The text.", "> More.", "", "> Warning:\tx"]);
        assert_eq!(found[0], (PROSE, "The text.".to_string()));
        assert_eq!(found[3], (PROSE, "x".to_string()));
        assert_eq!(heads(&["> Whatever: x"])[0].1, "x");
        // The `>` that leads a row is no prose, so the text of the rows joins as one paragraph.
        let rows = rows_of(&["> Note: The text", "> More.", "> > Deeper.", "    Lazy."]);
        let starts: Vec<usize> = rows.iter().map(|row| row.start).collect();
        assert_eq!(starts, [8, 2, 4, 0]);
        assert_eq!(rows[1].role, PROSE);
        assert!(!rows[1].begin);
        assert_eq!(rows_of(&["> No colon here."])[0].start, 2);
    }

    #[test]
    fn a_callout_in_a_paragraph_that_is_no_list_stays_prose() -> TestResult {
        let text = "/// Does a thing.\n/// Parameter x: not a callout.\nfunc f() {}\n";
        assert_eq!(prose_of("a.swift", text, &Tags::default())?, ["Does a thing.\nParameter x: not a callout."]);
        Ok(())
    }

    #[test]
    fn code_and_a_block_comment() -> TestResult {
        let text =
            "/**\n Does a thing.\n\n - Parameter x: The value.\n\n ```swift\n f(1)\n ```\n*/\nfunc f(x: Int) {}\n";
        assert_eq!(prose_of("a.swift", text, &Tags::default())?, ["Does a thing.", "The value."]);
        let reasons = reasons_of("a.swift", text, &Tags::default())?;
        for number in [6, 7, 8] {
            assert_eq!(reasons.get(&number), Some(&NotProseReason::Code), "line {number}");
        }
        Ok(())
    }

    #[test]
    fn a_doxygen_command_has_a_head_and_children() {
        // `parseDoxygenCommandOpening` in `BlockDirectiveParser.swift` takes `param` with a name, and `returns`.
        let found = heads(&["\\param x The x.", "  wraps.", "", "@returns The y.", "@note A note."]);
        assert_eq!(found[0], (PROSE, "The x.".to_string()));
        assert_eq!(found[1].0, PROSE);
        assert_eq!(found[3], (PROSE, "The y.".to_string()));
        assert_eq!(found[4], (PROSE, "A note.".to_string()));
        // A `param` with no name is no command, and a command that no table holds is none.
        // `@param` then opens a block directive of that name, and `\\foo` is nothing.
        assert_eq!(roles(&["@param", "\\foo bar"]), [MARKUP, None]);
        // A head with no text is syntax.
        assert_eq!(roles(&["\\returns", "The y."]), [MARKUP, None]);
    }

    #[test]
    fn a_doxygen_command_is_not_read_in_code() {
        assert_eq!(roles(&["```", "@param x y", "```"]), [CODE, CODE, CODE]);
        assert_eq!(roles(&["Text.", "", "    @param x y"]), [None, None, CODE]);
    }

    #[test]
    fn a_list_in_a_doxygen_command_is_no_callout() {
        // The parent of the list is a `DoxygenParameter`, not the document.
        assert_eq!(roles(&["\\param x The x.", "- Note: x"]), [PROSE, None]);
    }

    #[test]
    fn a_block_directive_is_syntax() {
        // `parseBlockDirectiveOpening` reads a line that opens with `@` and a name.
        // The arguments and the closing brace are syntax too.
        let found = roles(&["@Metadata {", "  @DisplayName(\"x\")", "}", "Text."]);
        assert_eq!(found, [MARKUP, MARKUP, MARKUP, None]);
        // A name with no brace is a directive that has no content: the whole line is syntax.
        assert_eq!(roles(&["@MainActor types", "Text."]), [MARKUP, None]);
        // The arguments continue on the next lines until the `)`.
        assert_eq!(roles(&["@Foo(a,", "  b)", "Text."]), [MARKUP, MARKUP, None]);
    }

    #[test]
    fn a_block_directive_holds_markdown_that_is_no_document_child() {
        // The list of a directive has the directive as parent, so `- Note:` is no callout there.
        let found = heads(&["@Foo {", "  - Note: x", "  > Note: y", "}"]);
        assert!(!rows_of(&["@Foo {", "  - Note: x", "}"])[1].begin);
        assert_eq!(found[2], (PROSE, "y".to_string()));
        // The first line of content sets the indent: four columns past it are code.
        assert_eq!(roles(&["@Foo {", "  text", "", "      code", "}"]), [MARKUP, PROSE, None, CODE, MARKUP]);
    }

    #[test]
    fn a_directive_in_a_fence_or_in_code_is_no_directive() {
        // `isCodeFenceOrIndentedCodeBlock` guards the opening.
        assert_eq!(roles(&["```swift", "@Option var x", "```"]), [CODE, CODE, CODE]);
        assert_eq!(roles(&["Text.", "", "    @Option var x"]), [None, None, CODE]);
    }

    #[test]
    fn a_line_run_ends_at_a_directive() {
        let found = roles(&["Text.", "@Foo", "More."]);
        assert_eq!(found, [None, MARKUP, None]);
    }

    /// Returns the text of each comment row that `source_text` gives for `src`.
    fn texts_of(src: &str) -> Result<Vec<String>, Box<dyn std::error::Error>> {
        use crate::comments::extract::comments_of;
        let comments = comments_of("a.swift", src).ok_or("no comments")?;
        let lines: Vec<String> = src.lines().map(str::to_string).collect();
        let numbers: Vec<usize> = comments.keys().copied().collect();
        let texts = SwiftDoc.source_text(&lines, &comments, &numbers).ok_or("no source text")?;
        for ((number, (text, columns)), _) in numbers.iter().zip(&texts).zip(0..) {
            assert_eq!(columns.len(), text.len());
            for (at, ch) in text.char_indices() {
                let column = usize::try_from(columns[at].ok_or("no column")?)?;
                assert!(lines[number - 1][column..].starts_with(ch));
            }
        }
        Ok(texts.into_iter().map(|(text, _)| text).collect())
    }

    #[test]
    fn a_line_comment_loses_its_marker_and_the_least_indent() -> TestResult {
        // `getLineList` drops `///`, and `linesWithoutLeadingWhitespace` the least indent of the non-blank lines.
        assert_eq!(texts_of("/// a\n///   b\n///\n///  c\nfunc f() {}\n")?, ["a", "  b", "", " c"]);
        // A line with no indent leaves the others as they are.
        assert_eq!(texts_of("///a\n/// b\nfunc f() {}\n")?, ["a", " b"]);
        Ok(())
    }

    #[test]
    fn a_block_comment_loses_its_markers_and_its_art() -> TestResult {
        // `getLineList` drops `/**`, the first newline, `*/`, and the art ` * ` of each line when the first has it.
        let art = "  /**\n   * a\n   *\n   *   b\n   */\n  func f() {}\n";
        assert_eq!(texts_of(art)?, ["", "a", "", "  b", "   "]);
        // With no art, the least indent goes.
        let plain = "/**\n   a\n    b\n*/\nfunc f() {}\n";
        assert_eq!(texts_of(plain)?, ["", "a", " b"]);
        // The text on the line of the marker stays.
        assert_eq!(texts_of("/** a\n    b */\nfunc f() {}\n")?, ["a", "   b "]);
        Ok(())
    }
}
