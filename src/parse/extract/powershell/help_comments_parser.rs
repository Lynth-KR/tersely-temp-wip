// SPDX-License-Identifier: MIT
//! This module ports the functions of `HelpCommentsParser.cs` in PowerShell v7.7.1 that decide the boundaries of
//! comment-based help.
//! They are `CollectCommentText`, `GetSection`, `GetExampleSections`, `AnalyzeCommentBlock`, `IsCommentHelpText`,
//! `GetCommentBlock`, `GetPrecedingCommentBlock`, `GetParameterComments` and `GetHelpCommentTokens`.
//! The rest of the file builds the MAML of the help, finds the help file and forwards to a remote session, which no
//! boundary needs.
//!
//! The regular expressions are those of the original.
//! A function retains its name in Rust casing.
//! A comment line retains the place of its bytes, because the original returns strings and the reader needs places.
//! The tokens contain no `NewLine`: each loop of the original skips one, and none of its tests reads one.

use std::ops::Range;
use std::sync::LazyLock;

use regex::Regex;

use crate::compile_regex;
use crate::parse::ir::map::Place;
use crate::text::position::{ByteInLine, ByteOffset, LineNumber, raw_byte_range};

/// This pattern is `directive` of the original.
static DIRECTIVE: LazyLock<Regex> = LazyLock::new(|| compile_regex(r"^\s*\.(\w+)(\s+(\S.*))?\s*$"));
/// This pattern is `blankline` of the original.
static BLANKLINE: LazyLock<Regex> = LazyLock::new(|| compile_regex(r"^\s*$"));
/// This is the prompt pattern of `GetExampleSections`.
static EXAMPLE_PROMPT: LazyLock<Regex> = LazyLock::new(|| compile_regex(r"^.*?>"));
/// This is the pattern of `GetExampleSections` that splits the code from the remarks.
static EXAMPLE_SPLIT: LazyLock<Regex> = LazyLock::new(|| compile_regex(r"(?s)^(.*?)\r?\n\r?\n(.*)$"));

/// This constant is `CommentBlockProximity` of the original.
const COMMENT_BLOCK_PROXIMITY: usize = 2;

/// The documentation treats the comment of a parameter as the one immediately before it.
/// The original uses `CommentBlockProximity`, so one blank line can appear between them, and reads the comments inside
/// the parameter and after it too.
/// The page is right and the tool patches around it, so the reader follows the page.
const PARAMETER_COMMENT_PROXIMITY: usize = 1;

/// This enum is the kind of a token of the PowerShell tokenizer that the functions distinguish.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TokenKind {
    Comment,
    /// This variant represents any token that is neither a comment nor a new line.
    Other,
}

/// This struct is a token of the file in the order of the source.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Token<'a> {
    pub(crate) kind: TokenKind,
    /// These are the 1-based lines of the first and the last byte.
    pub(crate) start_line: usize,
    pub(crate) end_line: usize,
    /// This is the byte offset in its line of the first byte.
    pub(crate) column: ByteInLine,
    /// This is the text of a comment, from `#` or `<#` to its last byte, and empty for another token.
    pub(crate) text: &'a str,
}

/// This marker type names `Token::text` for `ByteOffset<TokenTextBytes>`.
struct TokenTextBytes;

type TokenTextOffset = ByteOffset<TokenTextBytes>;

impl Token<'_> {
    #[must_use]
    fn text_in(&self, range: &Range<TokenTextOffset>) -> &str {
        &self.text[raw_byte_range(range)]
    }

    /// Returns the byte offset in the source line of the byte at `position` of `text`.
    /// The position must be on the first line of the token, where `column` applies.
    #[must_use]
    fn source_offset_of(&self, position: TokenTextOffset) -> ByteInLine {
        debug_assert!(
            self.text.get(..position.get()).is_some_and(|before| !before.contains('\n')),
            "the position {position} is not on the first line of the token"
        );
        self.column + position.get()
    }
}

/// This struct is a line of the text that `CollectCommentText` produces.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TextLine {
    /// This is the 1-based number of the source line.
    pub(crate) number: usize,
    /// This is the byte offset in the source line of the first byte of `text`.
    pub(crate) start: ByteInLine,
    pub(crate) text: String,
}

/// This marker type names `TextLine::text` for `ByteOffset<TextLineBytes>`.
pub(crate) struct TextLineBytes;

pub(crate) type TextLineOffset = ByteOffset<TextLineBytes>;

impl TextLine {
    #[must_use]
    pub(crate) fn text_from(&self, position: TextLineOffset) -> &str {
        &self.text[position.get()..]
    }

    #[must_use]
    pub(crate) fn place_at(&self, position: TextLineOffset) -> Place {
        Place::new(LineNumber::new(self.number), self.start + position.get())
    }
}

/// Appends the lines of the comment `token` to `lines`, as `CollectCommentText` does.
pub(crate) fn collect_comment_text(token: &Token<'_>, lines: &mut Vec<TextLine>) {
    let text = token.text;
    if text.starts_with('<') {
        // The text contains `<#` at its start and `#>` at its end, and neither belongs to a line.
        let stop = text.len().saturating_sub(2).max(2);
        let mut start = TokenTextOffset::new(2);
        let mut number = token.start_line;
        let mut at = 2;
        // The original also ends a line at a carriage return that no line feed follows.
        // Tersely counts a line end as `\n` or `\r\n` only.
        // A lone `\r` was the line end of Mac OS 9, and no file of the corpus has one.
        // The extraction splits a comment at `\n` too, so a line that the original splits has one place here.
        while at < stop {
            if text.as_bytes()[at] == b'\n' {
                let end = if at > start.get() && text.as_bytes()[at - 1] == b'\r' { at - 1 } else { at };
                lines.push(TextLine {
                    number,
                    start: if number == token.start_line { token.source_offset_of(start) } else { ByteInLine::ZERO },
                    text: token.text_in(&(start..TokenTextOffset::new(end))).to_string(),
                });
                start = TokenTextOffset::new(at + 1);
                number += 1;
            }
            at += 1;
        }
        let rest = token.text_in(&(start..TokenTextOffset::new(stop).max(start)));
        let last = rest.strip_suffix('\r').unwrap_or(rest);
        lines.push(TextLine {
            number,
            start: if number == token.start_line { token.source_offset_of(start) } else { ByteInLine::ZERO },
            text: last.to_string(),
        });
    } else {
        // The original skips every `#` at the start, because it is a common convention to write more than one.
        let hashes = TokenTextOffset::new(text.bytes().take_while(|&byte| byte == b'#').count());
        lines.push(TextLine {
            number: token.start_line,
            start: token.source_offset_of(hashes),
            text: token.text_in(&(hashes..TokenTextOffset::new(text.len()))).to_string(),
        });
    }
}

/// This struct is the text of a section, as the lines that `GetSection` collected.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Section {
    pub(crate) lines: Vec<SectionLine>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SectionLine {
    /// This is the index of the line in the lines of the comment block.
    pub(crate) index: usize,
    /// This is the byte offset in `TextLine::text` after the blanks that the line loses at its start.
    /// The indent of the first line of the section determines how many blanks each line loses.
    pub(crate) skip: TextLineOffset,
}

impl Section {
    /// Returns the string that `GetSection` returns: each line without its skipped bytes, and a line feed after it.
    pub(crate) fn to_text(&self, lines: &[TextLine]) -> String {
        let mut text = String::new();
        for line in &self.lines {
            text.push_str(lines[line.index].text_from(line.skip));
            text.push('\n');
        }
        text
    }
}

fn is_section_blank(ch: char) -> bool {
    ch == ' ' || ch == '\t' || ch == '\u{a0}'
}

/// Collects the text of a section, as `GetSection` does.
/// `i` is the index of the keyword line, and `GetSection` leaves it on the last line that it collected.
/// A parameter comment has no keyword line, so its `i` starts at -1.
pub(crate) fn get_section(lines: &[TextLine], i: &mut isize) -> Section {
    let mut capturing = false;
    let mut count_leading_ws = 0usize;
    let mut section = Section::default();
    *i += 1;
    while let Some(index) = usize::try_from(*i).ok().filter(|&index| index < lines.len()) {
        let line = &lines[index].text;
        if !capturing && BLANKLINE.is_match(line) {
            *i += 1;
            continue;
        }
        if DIRECTIVE.is_match(line) {
            // Any keyword ends the section, also an unknown one.
            *i -= 1;
            break;
        }
        if !capturing {
            count_leading_ws = line.chars().take_while(|&ch| is_section_blank(ch)).count();
        }
        capturing = true;
        let skip = TextLineOffset::new(
            line.chars().take(count_leading_ws).take_while(|&ch| is_section_blank(ch)).map(char::len_utf8).sum(),
        );
        section.lines.push(SectionLine { index, skip });
        *i += 1;
    }
    section
}

/// This struct is where `GetExampleSections` splits the text of an `.EXAMPLE`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ExampleSplit {
    /// This is the byte offset in the text of the first byte of the remarks, or `None` when the text has no remarks.
    pub(crate) remarks: Option<usize>,
}

/// Splits the text `content` of an `.EXAMPLE` section, as `GetExampleSections` does.
/// The prompt, `^.*?>` of the first line, and the code belong to the part before `remarks`.
pub(crate) fn get_example_sections(content: &str) -> ExampleSplit {
    let prompt = EXAMPLE_PROMPT.find(content).map_or(0, |found| found.end());
    let rest = &content[prompt..];
    ExampleSplit {
        remarks: EXAMPLE_SPLIT.captures(rest).and_then(|caps| caps.get(2)).map(|group| prompt + group.start()),
    }
}

/// This enum is a keyword of comment-based help.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Keyword {
    Synopsis,
    Description,
    Notes,
    Link,
    Example,
    Inputs,
    Outputs,
    Component,
    Role,
    Functionality,
    Parameter,
    ForwardHelpTargetName,
    ForwardHelpCategory,
    RemoteHelpRunspace,
    ExternalHelp,
}

/// This struct is a keyword line of a help block with the section that follows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Directive {
    /// This is the index of the keyword line in the lines of the block.
    pub(crate) line: usize,
    pub(crate) keyword: Keyword,
    /// For a keyword that accepts a text, this is the byte range in the line of the text after the keyword.
    pub(crate) value: Option<Range<TextLineOffset>>,
    /// This is the section of a keyword whose text follows it on the next lines.
    pub(crate) section: Option<Section>,
}

/// Analyzes the lines of a comment block, as `AnalyzeCommentBlock` does.
/// It returns `None` when the block is not help.
/// Such a block has no keyword line, or a line that is neither a keyword line nor a blank line.
/// It can also contain a keyword that the original rejects.
pub(crate) fn analyze_comment_block(lines: &[TextLine]) -> Option<Vec<Directive>> {
    let mut found = Vec::new();
    let mut i: isize = 0;
    while let Some(index) = usize::try_from(i).ok().filter(|&index| index < lines.len()) {
        if let Some(caps) = DIRECTIVE.captures(&lines[index].text) {
            let name = caps.get(1).map_or("", |group| group.as_str()).to_uppercase();
            let (keyword, value, section) = if let Some(value) = caps.get(3) {
                let keyword = match name.as_str() {
                    "PARAMETER" => Keyword::Parameter,
                    "FORWARDHELPTARGETNAME" => Keyword::ForwardHelpTargetName,
                    "FORWARDHELPCATEGORY" => Keyword::ForwardHelpCategory,
                    "REMOTEHELPRUNSPACE" => Keyword::RemoteHelpRunspace,
                    "EXTERNALHELP" => Keyword::ExternalHelp,
                    _ => return None,
                };
                let section = (keyword == Keyword::Parameter).then(|| get_section(lines, &mut i));
                (keyword, Some(TextLineOffset::new(value.start())..TextLineOffset::new(value.end())), section)
            } else {
                let keyword = match name.as_str() {
                    "SYNOPSIS" => Keyword::Synopsis,
                    "DESCRIPTION" => Keyword::Description,
                    "NOTES" => Keyword::Notes,
                    "LINK" => Keyword::Link,
                    "EXAMPLE" => Keyword::Example,
                    "INPUTS" => Keyword::Inputs,
                    "OUTPUTS" => Keyword::Outputs,
                    "COMPONENT" => Keyword::Component,
                    "ROLE" => Keyword::Role,
                    "FUNCTIONALITY" => Keyword::Functionality,
                    _ => return None,
                };
                (keyword, None, Some(get_section(lines, &mut i)))
            };
            found.push(Directive { line: index, keyword, value, section });
        } else if !BLANKLINE.is_match(&lines[index].text) {
            return None;
        }
        i += 1;
    }
    (!found.is_empty()).then_some(found)
}

/// Returns the lines of the comment tokens `block`, as `AnalyzeCommentBlock` collects them.
pub(crate) fn block_lines(tokens: &[Token<'_>], block: &[usize]) -> Vec<TextLine> {
    let mut lines = Vec::new();
    for &index in block {
        collect_comment_text(&tokens[index], &mut lines);
    }
    lines
}

/// Reports whether the comment tokens `block` are a help block, as `IsCommentHelpText` does.
pub(crate) fn is_comment_help_text(tokens: &[Token<'_>], block: &[usize]) -> bool {
    !block.is_empty() && analyze_comment_block(&block_lines(tokens, block)).is_some()
}

/// Returns the comment tokens that start at `*start` and follow each other, as `GetCommentBlock` does.
/// It leaves `*start` on the token that ends the block.
pub(crate) fn get_comment_block(tokens: &[Token<'_>], start: &mut usize) -> Vec<usize> {
    let mut result = Vec::new();
    // The block can start after any blank lines.
    let mut next_max_start_line = usize::MAX;
    for (i, current) in tokens.iter().enumerate().skip(*start) {
        if current.start_line > next_max_start_line {
            *start = i;
            break;
        }
        if current.kind == TokenKind::Comment {
            result.push(i);
            next_max_start_line = current.end_line + 1;
        } else {
            // A token that is neither a comment nor a new line ends the block.
            *start = i;
            break;
        }
    }
    result
}

/// Returns the comment tokens before the token `token_index` that follow each other.
/// This is what `GetPrecedingCommentBlock` does.
/// The last of them ends at most `proximity` lines above the line of the token.
pub(crate) fn get_preceding_comment_block(tokens: &[Token<'_>], token_index: usize, proximity: usize) -> Vec<usize> {
    let mut result = Vec::new();
    let mut min_end_line = tokens[token_index].start_line.saturating_sub(proximity);
    for i in (0..token_index).rev() {
        let current = &tokens[i];
        if current.end_line < min_end_line {
            break;
        }
        if current.kind == TokenKind::Comment {
            result.push(i);
            min_end_line = current.start_line.saturating_sub(1);
        } else {
            break;
        }
    }
    result.reverse();
    result
}

/// This struct is a function and its places in the tokens, as `GetHelpCommentTokens` needs them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Function {
    /// This is the token of the keyword `function` or `filter`.
    pub(crate) keyword: usize,
    /// This is the token `{` of its body, and the token `}` that ends it.
    pub(crate) open: usize,
    pub(crate) close: usize,
    /// These are the first tokens of its parameters.
    pub(crate) parameters: Vec<usize>,
}

/// This struct is a script file, as `GetHelpCommentTokens` needs it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Script {
    /// This is the line of the first statement when it is a function.
    pub(crate) first_function_line: Option<usize>,
    /// These are the first tokens of the parameters of its `param` block.
    pub(crate) parameters: Vec<usize>,
}

/// This enum is what a call of `GetHelpCommentTokens` asks for.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Owner<'a> {
    Function(&'a Function),
    Script(&'a Script),
}

/// This struct is what `GetHelpCommentTokens` finds for one owner.
/// It contains the tokens of each help block and of each comment of a parameter.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Found {
    pub(crate) blocks: Vec<Vec<usize>>,
    pub(crate) parameters: Vec<Vec<usize>>,
}

/// Returns the comments of each parameter, as `GetParameterComments` does for the comment before it.
fn get_parameter_comments(tokens: &[Token<'_>], parameters: &[usize]) -> Vec<Vec<usize>> {
    parameters
        .iter()
        .map(|&first| {
            let mut block = get_preceding_comment_block(tokens, first, PARAMETER_COMMENT_PROXIMITY);
            // A comment that follows code on its line, such as the one after `$A,`, belongs to that line.
            // The comment directly before a parameter appears on lines of its own.
            if let Some(&head) = block.first()
                && head > 0
                && tokens[head - 1].kind != TokenKind::Comment
                && tokens[head - 1].end_line == tokens[head].start_line
            {
                block.remove(0);
            }
            block
        })
        .filter(|block| !block.is_empty())
        .collect()
}

/// Finds the help blocks of `owner` and the comments of its parameters, as `GetHelpCommentTokens` does.
/// The original returns the first help block that it finds.
/// The reader reads each, so this continues after a block, and a block that two places find is one.
/// `tokens` ends with a token that is not a comment, as the tokens of the tokenizer end with `EndOfInput`.
pub(crate) fn get_help_comment_tokens(tokens: &[Token<'_>], owner: Owner<'_>) -> Found {
    let mut found = Found::default();
    let mut add = |block: Vec<usize>| {
        if !found.blocks.contains(&block) {
            found.blocks.push(block);
        }
    };
    let (mut start, last_token_index, parameters) = match owner {
        Owner::Function(function) => {
            // The block before the keyword is a candidate, then the beginning and the end of the body.
            let block = get_preceding_comment_block(tokens, function.keyword, COMMENT_BLOCK_PROXIMITY);
            if is_comment_help_text(tokens, &block) {
                add(block);
            }
            (function.open + 1, function.close, &function.parameters)
        }
        Owner::Script(script) => (0, tokens.len() - 1, &script.parameters),
    };
    loop {
        let before = start;
        let block = get_comment_block(tokens, &mut start);
        if block.is_empty() {
            break;
        }
        if is_comment_help_text(tokens, &block) {
            if let Owner::Script(script) = owner
                && let Some(function_line) = script.first_function_line
            {
                // The block belongs to the first function of the script, unless two blank lines or more separate them.
                let last = block.last().map_or(0, |&index| tokens[index].end_line);
                if function_line.saturating_sub(last) <= COMMENT_BLOCK_PROXIMITY {
                    break;
                }
            }
            add(block);
        }
        // `get_comment_block` leaves `start` in place when the block reaches the end of `tokens`.
        // Without this test, the loop reads the same block again and never ends.
        if start == before {
            break;
        }
    }
    let block = get_preceding_comment_block(tokens, last_token_index, tokens[last_token_index].start_line);
    if is_comment_help_text(tokens, &block) {
        add(block);
    }
    if !found.blocks.is_empty() {
        found.parameters = get_parameter_comments(tokens, parameters);
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Returns a comment token with `text`, which starts at the byte 4 of the line 3.
    fn comment_token(text: &str) -> Token<'_> {
        Token {
            kind: TokenKind::Comment,
            start_line: 3,
            end_line: 3 + text.matches('\n').count(),
            column: ByteInLine::new(4),
            text,
        }
    }

    /// Returns the number, the start and the text of each line that `collect_comment_text` produces for `text`.
    fn collected_lines(text: &str) -> Vec<(usize, ByteInLine, String)> {
        let mut lines = Vec::new();
        collect_comment_text(&comment_token(text), &mut lines);
        lines.into_iter().map(|line| (line.number, line.start, line.text)).collect()
    }

    #[test]
    fn only_the_first_line_of_a_block_comment_starts_after_the_column_of_its_token() {
        assert_eq!(
            collected_lines("<# One.\n  Two. #>"),
            [(3, ByteInLine::new(6), " One.".to_string()), (4, ByteInLine::ZERO, "  Two. ".to_string())]
        );
    }

    #[test]
    fn a_line_comment_starts_after_every_hash_that_opens_it() {
        assert_eq!(collected_lines("## Text."), [(3, ByteInLine::new(6), " Text.".to_string())]);
    }

    #[test]
    fn a_help_line_places_each_byte_after_its_start() {
        let line = TextLine { number: 2, start: ByteInLine::new(5), text: "  Text.".to_string() };
        assert_eq!(line.text_from(TextLineOffset::new(2)), "Text.");
        assert_eq!(line.place_at(TextLineOffset::new(2)), Place::new(LineNumber::new(2), ByteInLine::new(7)));
    }

    #[test]
    #[cfg(debug_assertions)]
    #[should_panic(expected = "is not on the first line of the token")]
    fn a_position_after_the_first_line_of_a_token_has_no_source_offset() {
        assert_eq!(comment_token("<# One.\nTwo. #>").source_offset_of(TokenTextOffset::new(9)), ByteInLine::ZERO);
    }
}
