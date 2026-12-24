// SPDX-License-Identifier: MIT
//! This module defines the spellings and source positions of directives that other tools recognize.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::{LazyLock, OnceLock};

use regex::{Regex, RegexSet};

use crate::text::position::{ByteInLine, LineNumber};

use super::extract::{Comment, comment_line_range};
use super::ir::map::Place;
use super::kind::FileKind;
use super::language::Language;
use super::line_opening::CODE;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Treatment {
    Reason,
    Skip,
}

enum Handling {
    Reason,
    Skip,
    Pyright,
    Luacheck,
    EslintFallthrough,
}

impl Handling {
    fn treatment(&self, directive: &str) -> Treatment {
        let suppresses = match self {
            Self::Reason => true,
            Self::Skip | Self::EslintFallthrough => false,
            Self::Pyright => directive
                .split(',')
                .filter_map(|operand| operand.split_once('='))
                .any(|(_, value)| matches!(value.trim(), "false" | "none")),
            Self::Luacheck => {
                let options = directive.split_once(':').map_or("", |(_, options)| options.trim_start());
                let options = options.strip_prefix("push").unwrap_or(options);
                options.split(',').any(|part| part.split_whitespace().next() == Some("ignore"))
            }
        };
        if suppresses { Treatment::Reason } else { Treatment::Skip }
    }
}

#[derive(Clone, Copy)]
enum Position {
    Any,
    Own,
    Trailing,
    Header,
    First,
    FirstTwo,
    ColumnOne,
    Vim,
    Emacs,
    LocalStart,
    LocalEnd,
    TypeIgnore,
    TypeScriptNext,
    /// This variant matches the comment at the end of a case of a `switch` (`Comment::ends_switch_case`).
    /// ESLint 9.39.1 and Checkstyle 10.26.1 read each `//` line as a comment of its own.
    /// So only the last line of a run of `//` lines matches.
    CaseEnd,
    SameLine,
    SingleLineComment,
    /// This variant matches a `/** */` comment, the only comment whose tags Psalm 7.39.0 reads (`StatementsAnalyzer`).
    DocBlock,
}

struct Entry {
    #[cfg(test)]
    tool: &'static str,
    languages: &'static str,
    treatment: Handling,
    position: Position,
    key: &'static str,
    pattern: &'static str,
    #[cfg(test)]
    good: &'static str,
    #[cfg(test)]
    bad: &'static str,
}

macro_rules! directive {
    ($tool:literal, $languages:literal, $treatment:ident, $position:ident, $key:literal, $pattern:expr, $good:literal, $bad:literal) => {
        Entry {
            #[cfg(test)]
            tool: $tool,
            languages: $languages,
            treatment: Handling::$treatment,
            position: Position::$position,
            key: $key,
            pattern: $pattern,
            #[cfg(test)]
            good: $good,
            #[cfg(test)]
            bad: $bad,
        }
    };
}

macro_rules! luacheck_option {
    () => {
        concat!(
            r"(?:",
            r"(?:ignore|enable|only|(?:read[ _]+|new[ _]+(?:read[ _]+)?|not[ _]+)?globals)(?:[ \t]+[^ \t,()]+)*",
            r"|std[ \t]+[^ \t,()]+",
            r"|(?:no[ _]+)?(?:global|unused(?:[ _]+(?:args|secondaries))?|redefined|self|compat|allow[ _]+defined(?:[ _]+top)?|module)",
            r"|no[ _]+max[ _]+(?:(?:(?:code|string|comment)[ _]+)?line[ _]+length|cyclomatic[ _]+complexity)",
            r"|max[ _]+(?:(?:(?:code|string|comment)[ _]+)?line[ _]+length|cyclomatic[ _]+complexity)[ \t]+-?[0-9]+",
            r")",
        )
    };
}

macro_rules! luacheck_options {
    ($prefix:literal) => {
        concat!(
            r"\A--[ \t]*(?P<directive>luacheck:[ \t]*",
            $prefix,
            luacheck_option!(),
            r"(?:[ \t]*,[ \t]*",
            luacheck_option!(),
            r")*)(?:[ \t]*\([^()]*\))*[ \t]*\z",
        )
    };
}

include!("tool_directives/table.rs");

static CODE_SPAN: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"`[^`]*`"));

/// Replaces each byte of a code span with `CODE`, so an example of a directive in backticks matches no row.
/// The other bytes retain their offsets.
/// The mask is not a blank, because a row can require a blank.
/// For example, `go/ast` requires a blank after `//export`, and ``//export`Foo` `` contains none.
fn mask_code_spans(text: &str) -> Cow<'_, str> {
    CODE_SPAN.replace_all(text, |captures: &regex::Captures<'_>| CODE.to_string().repeat(captures[0].len()))
}

// ESLint 9.39.1 excludes its other directive comments from the fallthrough check.
static ESLINT_DIRECTIVE: LazyLock<Regex> = LazyLock::new(|| {
    crate::compile_regex(r"\A(?:eslint(?:-env|-enable|-disable(?:(?:-next)?-line)?)?|exported|globals?)(?:\s|\z)")
});

/// This index groups the rows of the table by their keyword, and `keys` matches without regard to case.
/// So a comment that lacks the keyword of a row is not tested against the full pattern of that row.
struct KeywordIndex {
    keys: RegexSet,
    entries: Vec<Vec<usize>>,
}

// Most comments contain no directives.
// Look for a short part of each spelling before checking its syntax.
#[expect(clippy::expect_used, reason = "the table contains static regular expressions")]
static INDEX: LazyLock<KeywordIndex> = LazyLock::new(|| {
    let mut groups = BTreeMap::<_, Vec<_>>::new();
    for (id, entry) in TABLE.iter().enumerate() {
        groups.entry(entry.key).or_default().push(id);
    }
    let keys = regex::RegexSetBuilder::new(groups.keys())
        .case_insensitive(true)
        .unicode(false)
        .build()
        .expect("valid static tool directive key");
    KeywordIndex { keys, entries: groups.into_values().collect() }
});

fn candidate_ids(text: &str) -> impl Iterator<Item = usize> {
    INDEX.keys.matches(text).into_iter().flat_map(|id| INDEX.entries[id].iter().copied())
}

static PATTERNS: LazyLock<Vec<OnceLock<Regex>>> = LazyLock::new(|| TABLE.iter().map(|_| OnceLock::new()).collect());

fn compiled_pattern(id: usize) -> &'static Regex {
    PATTERNS[id].get_or_init(|| {
        let entry = &TABLE[id];
        crate::compile_regex(entry.pattern)
    })
}

#[derive(Debug)]
pub(super) struct ToolDirectiveMatch {
    pub(super) treatment: Treatment,
    pub(super) range: Range<ByteInLine>,
    pub(super) comment_range: Range<ByteInLine>,
}

pub(super) type ToolDirectiveMatches = BTreeMap<LineNumber, Vec<ToolDirectiveMatch>>;

/// This enum states how the tool directives on one line affect its prose.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum LineToolDirectives {
    /// A directive on the line excludes the whole line from prose.
    SkipLine,
    /// These byte ranges within the projected line text belong to directives whose trailing text stays prose.
    MaskRanges(Vec<Range<usize>>),
}

/// This struct stores the source places of the `Local Variables:` and `End:` markers that Emacs reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct LocalVariablesBounds {
    start: Place,
    end: Place,
}

struct FileContext<'a> {
    lines: &'a [&'a str],
    comments: &'a [Comment],
    local_variables: Option<LocalVariablesBounds>,
    language: Option<Language>,
}

impl FileContext<'_> {
    fn line(&self, line_number: LineNumber) -> &str {
        self.lines.get(line_number.index()).copied().unwrap_or_default()
    }

    /// Reports whether a line before all code, which no comment of `comments` contains, is blank or a dropped comment.
    /// The extraction drops the shebang of a file, and each magic comment at the start of a Ruby file.
    /// Before all code, each other line of Ruby that starts with `#` is in `comments`.
    fn is_blank_or_dropped_comment(&self, line_number: LineNumber) -> bool {
        let line = self.line(line_number);
        line.trim().is_empty()
            || line_number == LineNumber::FIRST && line.starts_with("#!")
            || self.language == Some(Language::Ruby) && line.trim_start().starts_with('#')
    }

    fn is_in_file_header(&self, line_number: LineNumber) -> bool {
        let mut expected_number = LineNumber::FIRST;
        let mut line_offset = ByteInLine::ZERO;
        for comment_line in
            self.comments.iter().flat_map(|comment| &comment.lines).take_while(|row| row.number <= line_number)
        {
            if comment_line.number != expected_number {
                if line_offset != ByteInLine::ZERO {
                    if !self.line(expected_number)[line_offset.get()..].trim().is_empty() {
                        return false;
                    }
                    expected_number = expected_number.next();
                }
                if !(expected_number.index()..comment_line.number.index())
                    .map(LineNumber::of_index)
                    .all(|number| self.is_blank_or_dropped_comment(number))
                {
                    return false;
                }
                expected_number = comment_line.number;
                line_offset = ByteInLine::ZERO;
            }
            if !self.line(expected_number)[line_offset.get()..comment_line.start.get()]
                .trim()
                .trim_start_matches('\u{feff}')
                .is_empty()
            {
                return false;
            }
            line_offset = comment_line.end();
        }
        true
    }

    fn allows_position(&self, position: Position, comment: &Comment, line_index: usize) -> bool {
        let comment_line = &comment.lines[line_index];
        let line_number = comment_line.number;
        let comment_start = comment_line.start;
        let comment_end = comment_line.end();
        let last_line = &comment.lines[comment.lines.len() - 1];
        let is_own_line = !comment.follows_code || line_index != 0;
        match position {
            Position::Any => true,
            Position::Own => is_own_line,
            Position::Trailing => !is_own_line,
            Position::ColumnOne => is_own_line && comment_start == ByteInLine::ZERO,
            Position::Header => is_own_line && self.is_in_file_header(line_number),
            Position::First => is_own_line && line_number == LineNumber::FIRST,
            Position::FirstTwo => {
                is_own_line
                    && (line_number == LineNumber::FIRST
                        || line_number == LineNumber::new(2)
                            && self.line(LineNumber::FIRST).trim_start().starts_with('#'))
            }
            // Vim 9.1.0000 reads a modeline only in the first and the last 5 lines (`do_modelines` in `buffer.c`).
            // The 5 is the default of the option `modelines`.
            Position::Vim => line_number.get() <= 5 || self.lines.len().saturating_sub(line_number.get()) < 5,
            Position::Emacs => {
                line_number == LineNumber::FIRST
                    || line_number == LineNumber::new(2) && self.line(LineNumber::FIRST).starts_with("#!")
            }
            Position::LocalStart => self.local_variables.is_some_and(|bounds| {
                bounds.start.line == line_number && (comment_start..comment_end).contains(&bounds.start.offset)
            }),
            Position::LocalEnd => self.local_variables.is_some_and(|bounds| {
                bounds.end.line == line_number && (comment_start..comment_end).contains(&bounds.end.offset)
            }),
            Position::TypeScriptNext => {
                is_own_line
                    && if comment.form.is_c_block() {
                        comment_line.number == last_line.number
                    } else {
                        comment_line
                            .text_with_syntax
                            .strip_prefix("//")
                            .is_some_and(|body| body.strip_prefix('/').unwrap_or(body).trim_start().starts_with('@'))
                    }
            }
            Position::TypeIgnore => !is_own_line || self.is_in_file_header(line_number),
            Position::SingleLineComment => {
                !matches!(
                    comment.form,
                    super::extract::CommentForm::Block(
                        super::language::BlockCommentKind::C | super::language::BlockCommentKind::Html
                    )
                ) || comment.lines.len() == 1
            }
            Position::DocBlock => is_php_docblock(comment),
            Position::CaseEnd => {
                comment.ends_switch_case && (comment.form.is_c_block() || line_index + 1 == comment.lines.len())
            }
            Position::SameLine => !is_own_line || !self.line(line_number)[comment_end.get()..].trim().is_empty(),
        }
    }
}

/// Reports whether `comment` is a PHP `T_DOC_COMMENT`, independently of `[doc-formats]`.
fn is_php_docblock(comment: &Comment) -> bool {
    comment.form.is_c_block()
        && comment.lines.first().is_some_and(|line| {
            super::extract::doc::is_php_docblock_opener(&line.text_with_syntax, comment.lines.len() > 1)
        })
}

/// Returns the places of the markers of the local variables list that Emacs 30.1 reads in `text`.
/// It returns `None` when `text` contains no such list.
/// The manual of Emacs ("Specifying File Variables") places the start of the list in the last 3000 characters.
/// The start is also on the last page, after the last form feed that starts a line.
/// Emacs reads the first `Local Variables:` there in uppercase or lowercase (`hack-local-variables--find-variables`).
/// The list ends at the first `End:` line after it with the same text before and after the marker.
/// Emacs reads a file with CRLF line ends as lines that end at a line feed, so a CRLF counts as one character.
fn local_variables(text: &str) -> Option<LocalVariablesBounds> {
    let bytes = text.as_bytes();
    let mut search_start = bytes.len();
    for _ in 0..3000 {
        if search_start == 0 {
            break;
        }
        search_start -= 1;
        while search_start > 0 && !text.is_char_boundary(search_start) {
            search_start -= 1;
        }
        if search_start > 0 && bytes[search_start] == b'\n' && bytes[search_start - 1] == b'\r' {
            search_start -= 1;
        }
    }
    let page_start = text[search_start..].rfind("\n\u{c}").map_or(search_start, |offset| search_start + offset);
    let marker_offset = page_start + text[page_start..].to_ascii_lowercase().find("local variables:")?;
    let line_start = text[..marker_offset].rfind('\n').map_or(0, |offset| offset + 1);
    let prefix = text[line_start..marker_offset].to_ascii_lowercase();
    let after_marker = marker_offset + "local variables:".len();
    let line_end = text[after_marker..].find('\n').map_or(text.len(), |offset| after_marker + offset);
    let suffix =
        text[after_marker..line_end].trim_end_matches('\r').trim_start_matches([' ', '\t']).to_ascii_lowercase();
    let mut end_offset = None;
    let mut cursor = (line_end + 1).min(text.len());
    while cursor < text.len() {
        let next_newline = text[cursor..].find('\n').map_or(text.len(), |offset| cursor + offset);
        let line = text[cursor..next_newline].trim_end_matches('\r').to_ascii_lowercase();
        let after_prefix = line.strip_prefix(prefix.as_str()).map(|tail| tail.trim_start_matches([' ', '\t']));
        if let Some(after_end) = after_prefix.and_then(|tail| tail.strip_prefix("end:"))
            && after_end.trim_start_matches([' ', '\t']) == suffix
        {
            end_offset = Some(cursor + line.len() - after_end.len() - "end:".len());
            break;
        }
        cursor = next_newline + 1;
    }
    let place_of = |byte_offset: usize| {
        let start_of_line = text[..byte_offset].rfind('\n').map_or(0, |offset| offset + 1);
        Place::new(
            LineNumber::new(text[..byte_offset].matches('\n').count() + 1),
            ByteInLine::new(byte_offset - start_of_line),
        )
    };
    Some(LocalVariablesBounds { start: place_of(marker_offset), end: place_of(end_offset?) })
}

/// Finds directives in the original comment syntax, before a prose reader changes its delimiters or whitespace.
/// Returns what `read` produces for the file `path` of the kind that its name determines.
/// The tests name their files by the path alone.
#[cfg(test)]
pub(super) fn read_named(path: &str, text: &str, comments: &[Comment]) -> ToolDirectiveMatches {
    FileKind::from_name(path).map(|kind| read(text, comments, kind)).unwrap_or_default()
}

/// A row matches a comment whose part or whose file has an identifier that the row names.
/// So a row of `javascript` matches a script of a component of Svelte, as ESLint reads its comments.
/// A row of `svelte` matches each comment of a component, as the compiler of Svelte reads each of them.
pub(super) fn read(text: &str, comments: &[Comment], kind: FileKind) -> ToolDirectiveMatches {
    let lines: Vec<&str> = text.lines().collect();
    let context =
        FileContext { lines: &lines, comments, local_variables: local_variables(text), language: kind.language() };
    let mut matches_by_line = ToolDirectiveMatches::new();
    for comment in comments {
        let part_id = comment.code_kind.map_or("", |part| part.id);
        for (line_index, comment_line) in comment.lines.iter().enumerate() {
            let masked_text = mask_code_spans(&comment_line.text_with_syntax);
            let comment_end = comment_line.end();
            for id in candidate_ids(&masked_text) {
                let entry = &TABLE[id];
                if !entry.languages.is_empty()
                    && !entry.languages.split(' ').any(|language_id| language_id == part_id || language_id == kind.id)
                {
                    continue;
                }
                if !context.allows_position(entry.position, comment, line_index)
                    || matches!(entry.treatment, Handling::EslintFallthrough)
                        && ESLINT_DIRECTIVE.is_match(masked_text.trim_start_matches(['/', '*']).trim_start())
                {
                    continue;
                }
                for captures in compiled_pattern(id).captures_iter(&masked_text) {
                    if let Some(body) = captures.name("directive") {
                        let treatment = entry.treatment.treatment(body.as_str());
                        matches_by_line.entry(comment_line.number).or_default().push(ToolDirectiveMatch {
                            treatment,
                            range: comment_line.source_range_of(&comment_line_range(body.range())),
                            comment_range: comment_line.start..comment_end,
                        });
                    }
                }
            }
        }
    }
    for line_matches in matches_by_line.values_mut() {
        // Tools sometimes accept the same spelling, so several rows can match at one position.
        // The match that requires a reason stays, even if another match is longer.
        // For example, the row of `go/ast` matches all of `//nolint:govet // reason`.
        // A suppression without a reason costs more than a reason that the directive does not need.
        // Among matches of the same treatment, the longest stays, so no part of the directive remains as prose.
        line_matches.sort_unstable_by_key(|matched| {
            (matched.range.start, matched.treatment == Treatment::Skip, std::cmp::Reverse(matched.range.end))
        });
        // A directive that requires no reason can contain one that requires a reason.
        // For example, the row of `go/ast` also matches all of `//file:noinspection GoUnusedFunction`.
        // Then both stay, because the suppression still needs its reason.
        let mut previous_end = ByteInLine::ZERO;
        let mut previous_suppression_end = ByteInLine::ZERO;
        line_matches.retain(|matched| {
            let requires_reason = matched.treatment == Treatment::Reason;
            let earliest_start = if requires_reason { previous_suppression_end } else { previous_end };
            if matched.range.start < earliest_start {
                return false;
            }
            previous_end = previous_end.max(matched.range.end);
            if requires_reason {
                previous_suppression_end = matched.range.end;
            }
            true
        });
    }
    matches_by_line
}

/// Projects the tool directive matches on `line_number` onto the slice `text` starting at `line_start`.
pub(super) fn line_directives_of(
    matches: &ToolDirectiveMatches,
    line_number: LineNumber,
    line_start: ByteInLine,
    text: &str,
) -> LineToolDirectives {
    let line_end = line_start + text.len();
    let mut ranges = Vec::new();
    for matched in matches.get(&line_number).into_iter().flatten() {
        let left = matched.range.start.max(line_start);
        let right = matched.range.end.min(line_end);
        if left >= right {
            continue;
        }
        if matched.treatment == Treatment::Skip {
            return LineToolDirectives::SkipLine;
        }
        ranges.push(left - line_start..right - line_start);
    }
    LineToolDirectives::MaskRanges(ranges)
}

#[cfg(test)]
mod tests;
