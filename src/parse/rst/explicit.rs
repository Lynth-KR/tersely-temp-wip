// SPDX-License-Identifier: MIT
//! This module ports the explicit markup of `docutils/parsers/rst/states.py` (docutils 0.23.1): footnotes, citations,
//! hyperlink targets, substitution definitions, directives and comments.
//!
//! A line that starts with `..` opens an explicit markup block, which contains the indented lines after it.
//! `Body.explicit_construct` tries each construct on the first line.
//! A block that no construct accepts is a comment.
//! A footnote and a citation contain a body, and the text of a `replace` directive contains words.
//! The other constructs contain no prose, so the reader retains where they end and what their lines are.

#![expect(
    clippy::unnecessary_wraps,
    reason = "each transition method has the signature that `Machine::transition` calls, and some of them raise a correction or the end of the lines"
)]

use std::sync::LazyLock;

use fancy_regex::Regex;

use super::directives;
use super::inliner::Text;
use super::statemachine::{Flow, Machine, Match, Node, R, anchored};
use super::states::{ListExtra, SIMPLENAME, State};
use crate::parse::pytext::{Line, char_len, is_blank, split_words};

/// This struct stores the patterns of `Body.explicit.patterns` and `Body.explicit.constructs`, which `states.py`
/// compiles with `re.VERBOSE`.
struct Explicit {
    footnote: Regex,
    citation: Regex,
    hyperlink_target: Regex,
    substitution_def: Regex,
    directive: Regex,
    /// This pattern ports `explicit.patterns.target`.
    target: Regex,
    /// This pattern ports `explicit.patterns.substitution`.
    substitution: Regex,
}

static EXPLICIT: LazyLock<Explicit> = LazyLock::new(|| {
    // This pattern is `Inliner.non_whitespace_escape_before`.
    let non_whitespace_escape_before = r"(?<![\s\x1c-\x1f\x00])";
    Explicit {
        footnote: anchored(&format!(r"\.\.[ ]+\[([0-9]+|\#|\#{SIMPLENAME}|\*)\]([ ]+|$)")),
        citation: anchored(&format!(r"\.\.[ ]+\[({SIMPLENAME})\]([ ]+|$)")),
        hyperlink_target: anchored(r"\.\.[ ]+_(?![ ]|$)"),
        substitution_def: anchored(r"\.\.[ ]+\|(?![ ]|$)"),
        directive: anchored(&format!(r"\.\.[ ]+({SIMPLENAME})[ ]?::([ ]+|$)")),
        target: anchored(&format!(
            r"(_|(?!_)(?P<quote>`?)(?![ `])(?P<name>.+?){non_whitespace_escape_before}(?P=quote))(?<!(?<!\x00):){non_whitespace_escape_before}[ ]?:([ ]+|$)"
        )),
        substitution: anchored(&format!(r"((?![ ])(?P<name>.+?){non_whitespace_escape_before}\|)([ ]+|$)")),
    }
});

/// This is the `MarkupError` that a construct of explicit markup raises.
/// `Body.explicit_construct` catches it and reads the block as a comment.
struct MarkupError;

impl Machine<'_> {
    /// Ports `Body.explicit_markup` (`parsers/rst/states.py`, line 2487).
    pub(super) fn body_explicit_markup(
        &mut self,
        m: &Match<'_>,
        context: &mut Vec<Line>,
        next: State,
    ) -> R<Option<State>> {
        let blank_finish = self.explicit_construct(m);
        self.explicit_list(blank_finish);
        *context = Vec::new();
        Ok(Some(next))
    }

    /// Ports `Explicit.explicit_markup` (`parsers/rst/states.py`, line 2791).
    pub(super) fn explicit_explicit_markup(
        &mut self,
        m: &Match<'_>,
        context: &mut Vec<Line>,
        next: State,
    ) -> R<Option<State>> {
        self.blank_finish = self.explicit_construct(m);
        *context = Vec::new();
        Ok(Some(next))
    }

    /// Ports `Body.anonymous` (`parsers/rst/states.py`, line 2525).
    pub(super) fn body_anonymous(&mut self, m: &Match<'_>, context: &mut Vec<Line>, next: State) -> R<Option<State>> {
        let blank_finish = self.anonymous_target(m);
        self.explicit_list(blank_finish);
        *context = Vec::new();
        Ok(Some(next))
    }

    /// Ports `Explicit.anonymous` (`parsers/rst/states.py`, line 2798).
    pub(super) fn explicit_anonymous(
        &mut self,
        m: &Match<'_>,
        context: &mut Vec<Line>,
        next: State,
    ) -> R<Option<State>> {
        self.blank_finish = self.anonymous_target(m);
        *context = Vec::new();
        Ok(Some(next))
    }

    /// Ports `Body.explicit_list` (`parsers/rst/states.py`, line 2510).
    /// A machine of the state `Explicit` reads the explicit markup blocks that follow one another.
    /// It ends at the first line that is not explicit markup.
    fn explicit_list(&mut self, blank_finish: bool) {
        let parsed = self.nested_list_parse(
            self.rest_lines(),
            self.abs_line_offset() + 1,
            Node::Other,
            State::Explicit,
            blank_finish,
            ListExtra::default(),
        );
        self.goto_line(parsed.offset);
    }

    /// Ports `Body.explicit_construct` (`parsers/rst/states.py`, line 2494).
    /// docutils reads the block as a comment after a `MarkupError` (`states.py`, line 2507, `self.comment(match)` after
    /// the loop).
    /// That call starts from the current line of the machine, which is the last line of the block that failed.
    /// It tries the constructs in the order of `explicit.constructs`.
    /// It reads the block as a comment when none matches or when the one that matches raises `MarkupError`.
    /// A comment that follows an error reads from the current line of the machine.
    /// That is the last line of the block that the construct consumed.
    /// The original does that, and so does the reader.
    fn explicit_construct(&mut self, m: &Match<'_>) -> bool {
        let line = &m.line.text;
        let ex = &*EXPLICIT;
        let result: Option<Result<bool, MarkupError>> = if ex.footnote.is_match(line).unwrap_or(false) {
            Some(Ok(self.footnote(m, &ex.footnote)))
        } else if ex.citation.is_match(line).unwrap_or(false) {
            Some(Ok(self.citation(m, &ex.citation)))
        } else if ex.hyperlink_target.is_match(line).unwrap_or(false) {
            Some(self.hyperlink_target(&ex.hyperlink_target, line, m))
        } else if ex.substitution_def.is_match(line).unwrap_or(false) {
            Some(self.substitution_def(&ex.substitution_def, line, m))
        } else if let Ok(Some(found)) = ex.directive.captures(line) {
            let end = found.get(0).map_or(0, |whole| whole.end());
            let name = found.get(1).map_or("", |name| name.as_str()).to_string();
            Some(Ok(self.directive(&name, end, m)))
        } else {
            None
        };
        match result {
            Some(Ok(blank_finish)) => blank_finish,
            Some(Err(MarkupError)) | None => self.comment(m),
        }
    }

    /// Ports `Body.footnote` (`parsers/rst/states.py`, line 2005): the label is markup, and the body is a nested body.
    fn footnote(&mut self, m: &Match<'_>, pattern: &Regex) -> bool {
        let end = pattern.find(&m.line.text).ok().flatten().map_or(0, |found| found.end());
        self.labelled_body(end, m)
    }

    /// Ports `Body.citation` (`parsers/rst/states.py`, line 2038).
    /// As in a footnote, the label is markup, and the body is a nested body.
    /// The label is a reference name.
    fn citation(&mut self, m: &Match<'_>, pattern: &Regex) -> bool {
        let end = pattern.find(&m.line.text).ok().flatten().map_or(0, |found| found.end());
        self.labelled_body(end, m)
    }

    /// Reads the body that a footnote or a citation contains after its label, which ends at `end` in the line.
    fn labelled_body(&mut self, end: usize, m: &Match<'_>) -> bool {
        let (indented, _indent, offset, blank_finish) =
            self.get_first_known_indented(char_len(&m.line.text[..end]), false, true, true);
        self.note_node(None, true);
        if !indented.is_empty() {
            self.nested_parse(indented, offset, self.scope, Node::Other);
        }
        blank_finish
    }

    /// Ports `Body.hyperlink_target` (`parsers/rst/states.py`, line 2057).
    /// The lines of the target join without a separator: `escaped += block[blockindex]` in `states.py` (line 2073).
    /// The reader retains that, because the match of the pattern depends on it.
    /// The target consumes the lines before a blank line, and `explicit.patterns.target` must match the lines joined
    /// from the first until it does.
    /// `MarkupError` says that none does.
    fn hyperlink_target(&mut self, pattern: &Regex, line: &str, m: &Match<'_>) -> Result<bool, MarkupError> {
        let end = pattern.find(line).ok().flatten().map_or(0, |found| found.end());
        let (block, _indent, _offset, blank_finish) =
            self.get_first_known_indented(char_len(&m.line.text[..end]), true, false, true);
        self.note_invisible();
        let escaped_lines: Vec<String> =
            block.data.iter().map(|line| Text::join(std::slice::from_ref(line)).escape2null().s).collect();
        let Some(first) = escaped_lines.first() else {
            return Err(MarkupError);
        };
        let mut escaped = first.clone();
        let mut index = 0;
        while !EXPLICIT.target.is_match(&escaped).unwrap_or(false) {
            index += 1;
            let Some(next) = escaped_lines.get(index) else {
                return Err(MarkupError);
            };
            escaped.push_str(next);
        }
        Ok(blank_finish)
    }

    /// Ports `Body.anonymous_target` (`parsers/rst/states.py`, line 2532).
    fn anonymous_target(&mut self, m: &Match<'_>) -> bool {
        let (_block, _indent, _offset, blank_finish) =
            self.get_first_known_indented(char_len(&m.line.text[..m.end()]), true, true, true);
        self.note_invisible();
        blank_finish
    }

    /// Ports `Body.substitution_def` (`parsers/rst/states.py`, line 2142).
    /// The lines of the name join with one space, as `escaped + ' ' + escape2null(...)` does in `states.py` (line
    /// 2158).
    /// The name of a substitution can span lines, and `explicit.patterns.substitution` must match the lines joined from
    /// the first until it does.
    /// A machine of the state `SubstitutionDef` reads the text after the name, and it accepts a directive such as
    /// `replace`.
    fn substitution_def(&mut self, pattern: &Regex, line: &str, m: &Match<'_>) -> Result<bool, MarkupError> {
        let end = pattern.find(line).ok().flatten().map_or(0, |found| found.end());
        let (mut block, _indent, mut offset, blank_finish) =
            self.get_first_known_indented(char_len(&m.line.text[..end]), false, false, true);
        // A substitution definition is `Invisible`, so it ends no metadata.
        self.note_comment();
        let Some(first) = block.data.first() else {
            return Err(MarkupError);
        };
        let mut escaped = Text::join(&[first.rstrip()]).escape2null().s;
        let mut block_index = 0;
        let (name, match_end) = loop {
            if let Ok(Some(found)) = EXPLICIT.substitution.captures(&escaped) {
                let name = found.name("name").map_or("", |name| name.as_str()).to_string();
                break (name, found.get(0).map_or(0, |whole| whole.end()));
            }
            block_index += 1;
            let Some(next) = block.data.get(block_index) else {
                return Err(MarkupError);
            };
            escaped = format!("{escaped} {}", Text::join(&[next.strip()]).escape2null().s);
        };
        // `del block[:blockindex]` removes the lines that only contained a part of the name.
        block.trim_start(block_index);
        // `block[0] = (block[0].strip() + ' ')[start:-1]`, where `start` counts back from the end of the joined text.
        // It retains the text after the name on the last line of the name.
        let rest_chars = char_len(&escaped) - char_len(&escaped[..match_end]);
        if let Some(first) = block.data.first_mut() {
            let stripped = first.strip();
            let total = char_len(&stripped.text);
            *first = if rest_chars >= total { stripped } else { stripped.drop_chars(total - rest_chars) };
        }
        if block.data.first().is_some_and(|line| line.text.is_empty()) {
            block.trim_start(1);
            offset += 1;
        }
        while block.data.last().is_some_and(|line| is_blank(&line.text)) {
            block.trim_end(1);
        }
        if block.is_empty() {
            return Ok(blank_finish);
        }
        if let Some(first) = block.data.first_mut() {
            *first = first.strip();
        }
        let node = Node::Substitution(split_words(&name).join(" "));
        let parsed =
            self.nested_list_parse(block, offset, node, State::SubstitutionDef, blank_finish, ListExtra::default());
        Ok(parsed.blank_finish)
    }

    /// Ports `Body.directive` (`parsers/rst/states.py`, line 2231) and `Body.run_directive`.
    /// A directive that the table names splits its block by its signature, and assigns the parts their kinds.
    /// A directive that no table names reads the rest of its block as a body.
    fn directive(&mut self, name: &str, end: usize, m: &Match<'_>) -> bool {
        let Some(signature) = directives::lookup(name) else {
            return self.unknown_directive(end, m.line);
        };
        let (indented, _indent, line_offset, blank_finish) =
            self.get_first_known_indented(char_len(&m.line.text[..end]), false, true, false);
        let block = self.parse_directive_block(indented, line_offset, &signature);
        self.run_directive_parts(&signature, block);
        blank_finish || self.is_next_line_blank()
    }

    /// Ports `SubstitutionDef.embedded_directive` (`parsers/rst/states.py`, line 2820).
    /// A substitution definition contains a directive such as `replace::` or `image::`.
    /// The machine reads the directive and ends, because a substitution definition contains one directive.
    /// The nodes of the directive are part of the substitution.
    /// So only the text of `replace` is prose, and every other embedded directive is markup (`prose.md`).
    /// The reader consumes the lines of such a directive and reads no part of them.
    pub(super) fn embedded_directive(&mut self, m: &Match<'_>, _context: &mut Vec<Line>) -> R<Option<State>> {
        let name = m.group(1).unwrap_or("").to_string();
        let blank_finish = match directives::lookup(&name) {
            Some(signature) if signature.content == directives::Content::Replace => self.directive(&name, m.end(), m),
            Some(_) => {
                let (_indented, _indent, _offset, blank_finish) =
                    self.get_first_known_indented(char_len(&m.line.text[..m.end()]), false, true, false);
                blank_finish || self.is_next_line_blank()
            }
            None => {
                let (_indented, _indent, _offset, blank_finish) =
                    self.get_first_known_indented(char_len(&m.line.text[..m.end()]), false, true, true);
                blank_finish
            }
        };
        if !self.at_eof() {
            self.blank_finish = blank_finish;
        }
        Err(Flow::Eof)
    }

    /// Ports `Body.comment` (`parsers/rst/states.py`, line 2427).
    /// The reader appends the text of a comment to `markup` at its first line, so a directive of Tersely in it applies.
    fn comment(&mut self, m: &Match<'_>) -> bool {
        let number = std::num::NonZeroU32::new(m.line.number).map(crate::text::position::LineNumber::from);
        if self.is_next_line_blank() {
            let first_comment_line = &m.line.text[m.end()..];
            if is_blank(first_comment_line) {
                // This is an empty comment, which the original calls "a tiny but practical wart".
                if let Some(number) = number {
                    self.memo.output.markup.entry(number).or_default().push(String::new());
                }
                self.note_comment();
                return true;
            }
            if first_comment_line.starts_with("end of inclusion from \"") {
                // No source text produces this log of an `include` directive, so the reader reads no comment.
                return true;
            }
        }
        let (mut indented, _indent, _offset, blank_finish) =
            self.get_first_known_indented(char_len(&m.line.text[..m.end()]), false, true, true);
        while indented.data.last().is_some_and(|line| is_blank(&line.text)) {
            indented.trim_end(1);
        }
        let text: Vec<&str> = indented.data.iter().map(|line| line.text.as_str()).collect();
        if let Some(number) = number {
            self.memo.output.markup.entry(number).or_default().push(text.join("\n"));
        }
        self.note_comment();
        blank_finish
    }

    /// Records a comment as a child of the node, which ends no metadata.
    fn note_comment(&mut self) {
        self.note_node(None, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_patterns_of_explicit_markup_compile() {
        let ex = &*EXPLICIT;
        assert!(ex.footnote.is_match(".. [1] text").unwrap_or(false));
        assert!(ex.citation.is_match(".. [CIT2002] text").unwrap_or(false));
        assert!(ex.directive.is_match(".. note:: text").unwrap_or(false));
        assert!(ex.target.is_match("name: http://a.b").unwrap_or(false));
        assert!(ex.substitution.is_match("name| replace:: x").unwrap_or(false));
    }
}
