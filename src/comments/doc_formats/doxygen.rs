// SPDX-License-Identifier: MIT
//! This module reads Doxygen comments in C and C++ (`///`, `//!`, `/** */`, and `/*! */`).
//! It follows Doxygen 1.18.0.
//! `commentcnv.l` expands the aliases, and `markdown.cpp` finds the code blocks and the lists of the body.
//! `commentscan.l` reads the commands and their arguments, and `docnode.cpp` and `doctokenizer.l` parse the text.

use std::collections::HashMap;
use std::sync::LazyLock;

use fancy_regex::{Captures as FancyCaptures, Regex as FancyRegex};
use regex::Regex;

use crate::comments::doc_formats::commonmark::indent_of;
use crate::comments::doc_formats::inline::{
    Closer, Edit, Scanner, outside_spans, scan_row, skip_spaces, skip_word, trim_stop,
};
use crate::comments::doc_formats::{DocFormat, DocStyle, Edited, Role, Row};
use crate::comments::extract::Language;
use crate::text::{Tags, span_ranges};

const INLINE_COMMANDS: &[&str] = &["a", "b", "c", "cite", "e", "em", "emoji", "link", "endlink", "n", "p", "ref"];

/// This enum says how a command takes its argument, and so which part of its row is prose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Head {
    /// The argument fills the row, as a name, a declaration, a file, a pattern or an option does.
    /// The row is markup.
    Row,
    /// This command starts a paragraph after its words, which are as many as the field says.
    Paragraph(usize),
    /// This command appears in a sentence or before a title, and its words are as many as the field says.
    /// The text after the words is prose, and the row is markup if no text follows.
    Inline(usize),
    /// This command holds a value: a name, a date, a version or a reference.
    /// Doxygen reads its text as a paragraph, but Tersely reads the value as markup in every format (ADR 22).
    /// The row and the rows of the paragraph after it are markup.
    Value,
    /// This command takes a title after its words, which are as many as the field says.
    /// Doxygen renders the title as text, and Tersely gives Vale a Markdown heading, so that the rules read a title.
    Title(usize),
    /// This command takes the name list of `\param` and its kin.
    Names,
    /// This command takes a key and two quoted titles, as `\xrefitem` does.
    XRef,
    /// This command takes a word or a parenthesized expression, as `\if` does.
    Guard,
}

/// The names of each kind come from the command table of `commentscan.l` (`docCmdMap`) and `cmdmapper.cpp`.
/// The kind of each is the argument grammar of its handler in `commentscan.l` and of its entry in `doc/commands.dox`.
const HEADS: &[(Head, &str)] = &[
    (
        Head::Row,
        "addindex category class concept copybrief copydetails copydoc cond def diafile dir docbookinclude \
         dontinclude dotfile enum example extends file fn headerfile idlexcept ifile iline image implements include \
         includedoc includelineno ingroup inherit interface iprefix iraise latexinclude line maninclude memberof \
         mermaidfile module mscfile namespace noop overload package plantumlfile property protocol qualifier \
         raisewarning refitem related relatedalso relates relatesalso rtfinclude showdate skip skipline snippet \
         snippetdoc snippetlineno struct typedef union until var verbinclude xmlinclude htmlinclude",
    ),
    (
        Head::Paragraph(0),
        "arg attention brief bug deprecated details important invariant li note post pre remark remarks result return \
         returns short test todo warning",
    ),
    (Head::Value, "author authors copyright date sa see since version"),
    (
        Head::Title(1),
        "addtogroup defgroup page paragraph requirement satisfies section subparagraph subsection subsubparagraph \
         subsubsection verifies weakgroup",
    ),
    (Head::Title(0), "mainpage name par vhdlflow"),
    (Head::Names, "param tparam retval throw throws exception"),
    (Head::XRef, "xrefitem"),
    (Head::Guard, "if ifnot elseif"),
    (Head::Inline(1), "anchor doxyconfig ianchor subpage"),
    (
        Head::Inline(0),
        "callergraph callgraph collaborationgraph directorygraph else endcode endcond enddocbookonly enddot endicode \
         endif endiliteral endiverbatim endhtmlonly endinternal endlatexonly endmanonly endmermaid endmsc endparblock \
         endrtfonly endsecreflist enduml endverbatim endxmlonly fileinfo groupgraph hidecallergraph hidecallgraph \
         hidecollaborationgraph hidedirectorygraph hideenumvalues hidegroupgraph hideincludedbygraph hideincludegraph \
         hideinheritancegraph hideinitializer hideinlinesource hiderefby hiderefs includedbygraph includegraph \
         inheritancegraph inheritdoc internal lineinfo nosubgrouping parblock private privatesection \
         protected protectedsection pure public publicsection secreflist showenumvalues showinitializer \
         showinlinesource showrefby showrefs static tableofcontents vhdlflow",
    ),
];

static HEAD_OF: LazyLock<HashMap<&'static str, Head>> = LazyLock::new(|| {
    HEADS.iter().flat_map(|&(head, names)| names.split_whitespace().map(move |name| (name, head))).collect()
});

/// This constant pairs each block command with the command that closes it.
/// `markdown.cpp` (`isBlockCommand`) and `commentscan.l` (`FormatBlock`) list the same blocks.
const BLOCKS: &[(&str, &str)] = &[
    ("code", "endcode"),
    ("icode", "endicode"),
    ("verbatim", "endverbatim"),
    ("iverbatim", "endiverbatim"),
    ("dot", "enddot"),
    ("msc", "endmsc"),
    ("mermaid", "endmermaid"),
    ("htmlonly", "endhtmlonly"),
    ("latexonly", "endlatexonly"),
    ("manonly", "endmanonly"),
    ("rtfonly", "endrtfonly"),
    ("docbookonly", "enddocbookonly"),
    ("xmlonly", "endxmlonly"),
    ("iliteral", "endiliteral"),
    ("startuml", "enduml"),
];

/// The state `<FormatBlock>` of `commentscan.l` ends a block on its end command when no name character follows it.
/// It takes `enduml` without that check.
/// The match includes the character after the command.
static END_RES: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    BLOCKS
        .iter()
        .map(|&(_, end)| {
            let tail = if end == "enduml" { "" } else { r"(?:[^A-Za-z0-9_]|\z)" };
            crate::compile_regex(&format!(r"[@\\]{end}{tail}"))
        })
        .collect()
});

/// The rule of a command in the state `<Comment>` of `commentscan.l` takes a name of letters and `_`.
/// So `@code1` is `@code`, and `@code_x` is another command.
static OPENER_RE: LazyLock<FancyRegex> = LazyLock::new(|| {
    let blocks = BLOCKS.iter().map(|(name, _)| *name).collect::<Vec<_>>().join("|");
    let pattern = format!(
        r"(?<![@\\])[@\\](?:(?P<block>{blocks})(?![A-Za-z_])(?:\{{[^}}\n]*\}})?|f(?P<formula>[$(\[]|\{{[^}}\n]+\}}\{{?))"
    );
    crate::compile_fancy_regex(&pattern)
});

fn is_trailing_doc(text: &str) -> Option<usize> {
    if text.starts_with('<')
        && !text.as_bytes().get(1).is_some_and(|b| b.is_ascii_alphabetic() || matches!(b, b'/' | b'!'))
    {
        Some(skip_spaces(text, 1))
    } else {
        None
    }
}

/// `cmdmapper.cpp` and `SPCMD1` and `SPCMD2` of `doctokenizer.l` give the commands inside a text.
/// `\a`, `\b`, `\e` and `\em` style a word, and `\c` and `\p` show it as code.
/// A name of letters, digits and `_` is one command.
static CLEAN_RE: LazyLock<FancyRegex> = LazyLock::new(|| {
    let pattern = [
        r"(?P<code>[@\\](?:c|p)\s+(?=\S))",
        r"(?P<link>[@\\](?:ref|link)\s+(?=\S))",
        r"(?P<end>\s*[@\\]endlink(?![A-Za-z0-9_]))",
        r"(?P<drop>[@\\](?:(?:a|b|e|em|n)(?![A-Za-z0-9_])[ \t]*|(?:emoji|cite)\s+\S+))",
        r#"(?P<escape>[@\\]([@\\&$#<>%"|.=+!?]|::|-{1,3}))"#,
        r"(?P<language>[@\\]~[A-Za-z-]*)",
    ]
    .join("|");
    crate::compile_fancy_regex(&pattern)
});

fn closer_of(found: &FancyCaptures<'_, str>) -> Option<Closer> {
    if let Some(block) = found.name("block") {
        let at = BLOCKS.iter().position(|(name, _)| *name == block.as_str())?;
        return Some(Closer::Plain(END_RES.get(at)?));
    }
    let word = match found.name("formula")?.as_str().chars().next()? {
        '$' => "f$",
        '(' => "f)",
        '[' => "f]",
        '{' => "f}",
        _ => return None,
    };
    Some(Closer::Command { word, whole: false })
}

/// This is a command that starts a row.
struct Command<'a> {
    /// The name that `commentscan.l` reads: letters and `_`.
    name: &'a str,
    /// The name that `commentcnv.l` reads for an alias: it adds digits and `-`.
    alias: &'a str,
    /// The byte after the name and its `{options}`.
    end: usize,
}

/// `<Comment>{B}*{CMD}[a-z_A-Z]+("{"[^}]*"}")?` of `commentscan.l` reads a command anywhere.
/// `replaceAliases` of `commentcnv.l` reads an alias before it, and the name of an alias is `[a-z_A-Z][a-z_A-Z0-9-]*`.
fn command_at(text: &str) -> Option<Command<'_>> {
    let start = skip_spaces(text, 0);
    let body = text[start..].strip_prefix(['@', '\\'])?;
    let name_len = body.bytes().take_while(|b| b.is_ascii_alphabetic() || *b == b'_').count();
    if name_len == 0 {
        return None;
    }
    let alias_len = name_len
        + body[name_len..].bytes().take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-')).count();
    let mut end = start + 1 + name_len;
    if let Some(options) = text[end..].strip_prefix('{')
        && let Some(close) = options.find('}')
    {
        end += close + 2;
    }
    Some(Command { name: &body[..name_len], alias: &body[..alias_len], end })
}

/// `PARAMIO` of `doctokenizer.l` reads a direction after `\param`, with blanks before it, as in `[in]` or `[in,out]`.
static DIRECTION_RE: LazyLock<Regex> = LazyLock::new(|| {
    crate::compile_regex(r"\A[ \t\r]*\[[ \t\r]*(?:in[ \t\r]*,?[ \t\r]*out|out[ \t\r]*,?[ \t\r]*in|in|out)[ \t\r]*\]")
});

/// `<St_Param>` of `doctokenizer.l` reads a name of a type before a variable, as in `int $x` or `A|B &$x`.
static TYPED_NAME_RE: LazyLock<Regex> = LazyLock::new(|| {
    let ty = r"\??[\\:A-Za-z_0-9\x{80}-\x{10FFFF}\-]+";
    let blanks = r"[ \t\r]*";
    let array = format!(r"(?:\[{blanks}\])*");
    crate::compile_regex(&format!(
        r"\A(?:{ty}{blanks}{array}{blanks}\|{blanks})*{ty}{blanks}{array}[ \t\r\n]+&?\$[A-Za-z_\x{{80}}-\x{{10FFFF}}][A-Za-z_0-9\x{{80}}-\x{{10FFFF}}\-]*"
    ))
});

/// Returns the length of the name that `doctokenizer.l` (`<St_Param>`) reads at the start of `text`.
/// Of its rules for a quoted name, a typed name and a word, the longest match wins, as in a lexer.
fn param_name_len(text: &str) -> usize {
    let quoted = text
        .strip_prefix('"')
        .and_then(|rest| rest.find(['"', '\n']).filter(|&at| at > 0 && rest[at..].starts_with('"')))
        .map_or(0, |at| at + 2);
    let typed = TYPED_NAME_RE.find(text).map_or(0, |found| found.end());
    let word = text.find([' ', '\t', '\n', ',', '@', '\\']).unwrap_or(text.len());
    quoted.max(typed).max(word)
}

/// `DocParamList::parse` of `docnode.cpp` reads names while the tokens are names, and a comma separates them.
/// It returns the byte where the names end.
fn names_end(text: &str, mut at: usize) -> usize {
    if !text[at..].is_empty() && !text[at..].starts_with(char::is_whitespace) {
        return at;
    }
    at = skip_spaces(text, at);
    loop {
        let len = param_name_len(&text[at..]);
        if len == 0 {
            return at;
        }
        at += len;
        let after = at + text[at..].len() - text[at..].trim_start_matches([' ', '\t', '\r']).len();
        if text[after..].starts_with(',') {
            at = skip_spaces(text, after + 1);
        } else {
            return at;
        }
    }
}

/// `commentscan.l` (`<PageDocArg1>{FILE}`) reads a name or a quoted text on the row.
fn name_end(text: &str, at: usize) -> usize {
    let start = skip_spaces(text, at);
    if let Some(rest) = text[start..].strip_prefix('"')
        && let Some(close) = rest.find('"')
    {
        return start + close + 2;
    }
    skip_word(text, start)
}

/// `commentscan.l` (`<XRefItemParam1>`, `<XRefItemParam2>`, `<XRefItemParam3>`) reads a key and two quoted titles.
fn xref_end(text: &str, at: usize) -> Option<usize> {
    let mut end = skip_word(text, at);
    for _ in 0..2 {
        let start = skip_spaces(text, end);
        let rest = text[start..].strip_prefix('"')?;
        end = start + rest.find('"')? + 2;
    }
    Some(end)
}

/// `commentscan.l` (`<GuardParam>`) reads a word or a parenthesized expression after `\if`.
fn guard_end(text: &str, at: usize) -> Option<usize> {
    let start = skip_spaces(text, at);
    if !text[start..].starts_with('(') {
        let word = text[start..].bytes().take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'));
        return Some(start + word.count());
    }
    let mut depth = 0usize;
    for (offset, ch) in text[start..].char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(start + offset + 1);
                }
            }
            _ => {}
        }
    }
    None
}

/// Reads the row that holds a command of Doxygen as the parser of the comment reads it.
/// It returns true if the row opens the value of a command that holds a value.
fn read_command(row: &mut Row, tags: &Tags) -> bool {
    // `commentscan.l` (`<Comment>{B}*{CMD}"{"`, `{CMD}"}"`) opens and closes a group of members.
    let text = row.text.trim_start();
    if let Some(group) = text.strip_prefix(['@', '\\']).filter(|rest| rest.starts_with(['{', '}'])) {
        let end = row.text.len() - group.len() + 1;
        row.head_at(end);
        return false;
    }
    let Some(Command { name, alias, end }) = command_at(&row.text) else {
        return false;
    };
    // The project tags play the role of `ALIASES`, which `commentcnv.l` expands before `commentscan.l` reads a command.
    if tags.contains(alias) || INLINE_COMMANDS.contains(&name) {
        return false;
    }
    // `docnode.cpp` (`DocPara::handleCommand`) keeps an unknown command, of either sigil, as a word of the text.
    let Some(&head) = HEAD_OF.get(name) else {
        return false;
    };
    let text = &row.text;
    let words = |count: usize| (0..count).fold(end, |at, _| name_end(text, at));
    match head {
        Head::Row => row.tag_markup(),
        Head::Value => {
            row.tag_markup();
            return true;
        }
        Head::Title(count) => {
            let start = skip_spaces(text, words(count));
            read_title(row, start, title_level(name));
        }
        Head::Paragraph(count) => {
            let start = skip_spaces(text, words(count));
            row.prose_from(start, true);
        }
        Head::Inline(count) => row.head_at(skip_spaces(text, words(count))),
        Head::Names => {
            let at = if name == "param" {
                end + DIRECTION_RE.find(&text[end..]).map_or(0, |found| found.end())
            } else {
                end
            };
            row.prose_from(skip_spaces(text, names_end(text, at)), true);
        }
        Head::XRef => match xref_end(text, end) {
            Some(at) => row.head_at(skip_spaces(text, at)),
            None => row.tag_markup(),
        },
        Head::Guard => match guard_end(text, end) {
            Some(at) => row.head_at(skip_spaces(text, at)),
            None => row.tag_markup(),
        },
    }
    false
}

/// Returns the level of the Markdown heading for the title of a command, from the level of its section.
fn title_level(name: &str) -> usize {
    match name {
        "subsection" => 2,
        "subsubsection" => 3,
        "paragraph" => 4,
        "subparagraph" => 5,
        "subsubparagraph" => 6,
        _ => 1,
    }
}

/// `commentscan.l` stores the title that starts at byte `from` as text (`<SectionTitle>`, `<GroupDocArg2>`).
/// The row becomes a Markdown heading, so that the rules read a title, which has no stop, and not a sentence.
/// A row without a title is markup.
fn read_title(row: &mut Row, from: usize, level: usize) {
    let title = row.text[from..].trim_end();
    if title.is_empty() {
        row.tag_markup();
        return;
    }
    let end = from + title.len();
    let mut edit = Edit::new(&row.text, &row.columns);
    edit.put(&format!("{} ", "#".repeat(level)), None);
    edit.drop(from);
    edit.keep(end);
    edit.drop(row.text.len());
    if let Some((text, columns)) = edit.done() {
        row.text = text;
        row.columns = columns;
    }
    row.prose();
}

/// `codeBlockIndent` of `markdown.cpp` gives the columns of indent beyond the text before that make code.
const CODE_INDENT: usize = 4;

/// Returns `text` with each tab expanded to the next multiple of 4 columns (`util.cpp`, `detab`, with `TAB_SIZE` 4).
fn detab(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut column = 0usize;
    for ch in text.chars() {
        if ch == '\t' {
            let stop = 4 - column % 4;
            out.extend(std::iter::repeat_n(' ', stop));
            column += stop;
        } else {
            out.push(ch);
            column += 1;
        }
    }
    out
}

fn spaces_at_start(line: &str) -> usize {
    line.bytes().take_while(|&b| b == b' ').count()
}

/// Returns the indent of a line without its list marker, as `computeIndentExcludingListMarkers` of `markdown.cpp` does.
/// The flags `is_digit` and `is_li` keep their value across the iterations, as the variables of the original do.
fn indent_excluding_list_marker(line: &str) -> usize {
    let data = line.as_bytes();
    let size = data.len();
    let at = |i: usize| data.get(i).copied().unwrap_or(b'\n');
    let (mut i, mut indent) = (0usize, 0usize);
    let (mut is_digit, mut is_li, mut skipped) = (false, false, false);
    while i < size {
        let c = data[i];
        let list_char = !skipped
            && (matches!(c, b'+' | b'-' | b'*')
                || (c == b'#' && i > 0 && data[i - 1] == b'-')
                || {
                    is_digit = (b'1'..=b'9').contains(&c);
                    is_digit
                }
                || {
                    is_li = size >= 3 && i + 3 < size && c == b'<' && data[i + 1..=i + 3].eq_ignore_ascii_case(b"li>");
                    is_li
                });
        if c != b' ' && !list_char {
            break;
        }
        if is_digit {
            let mut j = i + 1;
            while j < size && (data[j].is_ascii_digit() || data[j] == b'.') {
                if data[j] == b'.' {
                    if at(j + 1) == b' ' {
                        skipped = true;
                        indent += j + 1 - i;
                        i = j + 1;
                    }
                    break;
                }
                j += 1;
            }
        } else if is_li {
            i += 3;
            indent += 3;
            skipped = true;
        } else if c == b'-' && size >= 2 && i + 2 < size && data[i + 1] == b'#' && data[i + 2] == b' ' {
            skipped = true;
            i += 1;
            indent += 1;
        } else if c != b' ' && at(i + 1) == b' ' {
            skipped = true;
        }
        if at(i) != b' ' && !skipped {
            break;
        }
        indent += 1;
        i += 1;
    }
    indent
}

/// Returns the indent that a list marker gives, or 0 if the line holds none, as `isListMarker` of `markdown.cpp` does.
fn list_marker_indent(line: &str) -> usize {
    let list = indent_excluding_list_marker(line);
    if list > spaces_at_start(line) { list } else { 0 }
}

/// Reports whether the line holds one dot and nothing else, as `isEndOfList` of `markdown.cpp` does.
fn is_end_of_list(line: &str) -> bool {
    let line = line.trim_end_matches('\n');
    line.bytes().all(|b| matches!(b, b'.' | b' ' | b'\t')) && line.bytes().filter(|&b| b == b'.').count() == 1
}

/// `isFencedCodeBlock` of `markdown.cpp` opens a fence at the row if a run of the same character and length closes it.
/// The result is the row of that run and the byte where the run and the spaces after it end.
fn fence_end(rows: &[Row], index: usize, ref_indent: usize) -> Option<(usize, usize)> {
    let line = detab(&rows[index].text);
    let data = line.as_bytes();
    let indent = spaces_at_start(&line);
    if indent >= ref_indent + CODE_INDENT {
        return None;
    }
    let mark = if data.get(indent) == Some(&b'`') { b'`' } else { b'~' };
    let count = data[indent..].iter().take_while(|&&b| b == mark).count();
    if count < 3 {
        return None;
    }
    let mut at = indent + count;
    while data.get(at) == Some(&b' ') {
        at += 1;
    }
    if data.get(at) == Some(&b'{') {
        let language = at + 1;
        match data[language..].iter().position(|&b| b == b'}') {
            Some(close) => at = language + close + 1,
            None => at = language - 1,
        }
    } else if data.get(at).is_some_and(|&b| b == b'.' || b.is_ascii_alphabetic()) {
        if data[at] == b'.' {
            at += 1;
        }
        if data.get(at).is_some_and(u8::is_ascii_alphabetic) {
            at += 1;
            while data.get(at).is_some_and(|&b| b.is_ascii_alphanumeric() || b == b'+') {
                at += 1;
            }
        }
    }
    for (offset, row) in rows[index..].iter().enumerate() {
        let text = if offset == 0 { line.clone() } else { detab(&row.text) };
        let data = text.as_bytes();
        let mut i = if offset == 0 { at } else { 0 };
        while i < data.len() {
            if data[i] == mark {
                let run = data[i..].iter().take_while(|&&b| b == mark).count();
                i += run;
                while data.get(i) == Some(&b' ') {
                    i += 1;
                }
                if run == count {
                    return Some((index + offset, i));
                }
            }
            i += 1;
        }
    }
    None
}

/// This tracker finds the code blocks and the lists of a comment row by row, as `processBlocks` of `markdown.cpp` does.
struct DoxygenMarkdown {
    /// The smallest indent of the rows (`util.cpp`, `detab`), which `processBlocks` takes as its base indent.
    base: usize,
    current: usize,
    in_list: bool,
    new_block: bool,
    /// The base indent of the code block that holds the next rows, if one is open (`writeCodeBlock`).
    code: Option<usize>,
}

impl DoxygenMarkdown {
    fn new(rows: &[Row]) -> Self {
        let base = rows.iter().filter(|row| !row.blank()).map(|row| indent_of(&row.text)).min().unwrap_or(0);
        Self { base, current: base, in_list: false, new_block: false, code: None }
    }

    /// `isCodeBlock` of `markdown.cpp` makes an indented row code if an empty row comes before it.
    /// Its indent must exceed that of the row before the empty row by 4 columns, and the list marker does not count.
    /// The result is the base indent of the block.
    fn starts_code(&self, rows: &[Row], index: usize) -> Option<usize> {
        let line = detab(&rows[index].text);
        let indent = spaces_at_start(&line);
        if index == 0 || indent < CODE_INDENT || line.trim().is_empty() {
            return None;
        }
        if !rows[index - 1].blank() {
            return None;
        }
        let mut block = self.current;
        if index >= 2 {
            block = block.max(indent_excluding_list_marker(&format!("{}\n", detab(&rows[index - 2].text))));
        }
        (indent >= block + CODE_INDENT).then_some(block)
    }

    /// Decides the row as code, or returns false to let the commands decide it.
    /// It decides the rows after the row too when a fence ends later.
    fn reads(&mut self, rows: &mut [Row], index: usize) -> bool {
        let line = detab(&rows[index].text);
        if let Some(base) = self.code {
            if rows[index].blank() {
                return false;
            }
            if spaces_at_start(&line) >= base + CODE_INDENT {
                rows[index].untagged(Role::Code);
                return true;
            }
            self.code = None;
        }
        // `processBlocks` follows the lists with the text of each line, newline included.
        let line = format!("{line}\n");
        let indent = spaces_at_start(&line);
        if self.new_block {
            if self.in_list && indent < self.current {
                self.current = self.base;
                self.in_list = false;
            }
            self.new_block = false;
        }
        let marker = list_marker_indent(&line);
        if marker > 0 {
            if marker < self.current + CODE_INDENT {
                self.in_list = true;
                self.current = marker;
            }
        } else if is_end_of_list(&line) {
            self.in_list = false;
            self.current = 0;
        } else if line.trim().is_empty() {
            self.new_block = true;
        }
        // A command that opens a block of Doxygen at the start of a row goes first (`isBlockCommand`).
        let text = &rows[index].text;
        if text.starts_with(['@', '\\'])
            && OPENER_RE.captures(text).ok().flatten().is_some_and(|found| found.name("block").is_some())
        {
            return false;
        }
        if let Some((last, after)) = fence_end(rows, index, self.current) {
            for row in &mut rows[index..last] {
                row.untagged(Role::Code);
            }
            let closing = &mut rows[last];
            // The byte `after` counts the columns after `detab`, so a row with a tab keeps its text as code.
            if closing.text.contains('\t') || closing.text.get(after..).is_none_or(|rest| rest.trim().is_empty()) {
                closing.untagged(Role::Code);
            } else {
                closing.prose_from(after, false);
            }
            return true;
        }
        if let Some(base) = self.starts_code(rows, index) {
            self.code = Some(base);
            rows[index].untagged(Role::Code);
            return true;
        }
        false
    }
}

/// Classifies each row of a Doxygen comment block as prose, markup, or code.
fn read_doxygen(rows: &mut [Row], tags: &Tags) {
    let mut scanner = Scanner::new(&OPENER_RE, closer_of);
    let mut markdown = DoxygenMarkdown::new(rows);
    // This flag is true while the paragraph of a command that holds a value continues.
    let mut in_value = false;
    for index in 0..rows.len() {
        if rows[index].role.is_some() {
            in_value = false;
            continue;
        }
        if !scanner.is_open() && markdown.reads(rows, index) {
            in_value = false;
            continue;
        }
        let row = &mut rows[index];
        if row.blank() {
            in_value = false;
            continue;
        }
        if (scanner.is_open() || row.text.contains(['@', '\\'])) && scan_row(&mut scanner, row) {
            in_value = false;
            continue;
        }
        // `commentscan.l` ends the paragraph of a command at a blank row or at the next command that has a handler.
        if in_value {
            let next = command_at(&row.text)
                .is_some_and(|found| tags.contains(found.alias) || HEAD_OF.contains_key(found.name));
            if !next {
                row.tag_markup();
                continue;
            }
            in_value = false;
        }
        if index == 0
            && let Some(start) = is_trailing_doc(&row.text)
        {
            row.prose_from(start, false);
            continue;
        }
        in_value = read_command(row, tags);
        // `markdown.cpp` reads an indented row that is no code, in a paragraph or an item, as text.
        if row.role.is_none() && indent_of(&row.text) > 0 {
            row.prose();
        }
    }
}

/// Removes inline Doxygen commands from prose while preserving backtick spans and source columns.
fn clean_doxygen(text: &str, columns: &[Option<u32>]) -> Option<Edited> {
    if !text.contains(['@', '\\']) {
        return None;
    }
    let mut edit = Edit::new(text, columns);
    let spans = span_ranges(text);
    for caps in outside_spans(text, &spans, &CLEAN_RE) {
        let Some(m) = caps.get(0) else {
            continue;
        };
        edit.keep(m.start());
        if caps.name("code").is_some() || caps.name("link").is_some() {
            edit.drop(m.end());
            let end = trim_stop(text, m.end(), skip_word(text, m.end()));
            edit.code(m.end(), end, end);
        } else if caps.name("escape").is_some() {
            edit.drop(m.start() + 1);
            edit.keep(m.end());
        } else {
            edit.drop(m.end());
        }
    }
    edit.done()
}

pub(crate) struct Doxygen;

impl DocFormat for Doxygen {
    fn languages(&self) -> &'static [Language] {
        &[Language::C, Language::Cpp]
    }

    fn markers(&self) -> &'static [&'static str] {
        &["///", "//!", "/**", "/*!"]
    }

    fn read(&self, rows: &mut [Row], tags: &Tags, _style: DocStyle) {
        read_doxygen(rows, tags);
    }

    fn clean(&self, text: &str, columns: &[Option<u32>]) -> Option<Edited> {
        clean_doxygen(text, columns)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::comments::doc_formats::testing::applied;
    use crate::document::places_of;

    fn row(number: usize, text: &str) -> Row {
        let cols = places_of(text, 0);
        Row::new(number, text.to_string(), cols, "///")
    }

    #[test]
    fn reads_commands_blocks_trailing_and_markdown_code() {
        let tags = Tags::default();
        let mut rows = vec![
            row(1, "< The member text."),
            row(2, "@param[in] table The input table."),
            row(3, "@see Other::read"),
            row(4, "@code{.cpp}"),
            row(5, "int x = 1;"),
            row(6, "@endcode"),
            row(7, ""),
            row(8, "    indented_code();"),
        ];
        read_doxygen(&mut rows, &tags);
        assert_eq!(rows[0].role, Some(Role::Prose));
        assert_eq!(rows[0].start, 2);
        assert!(rows[0].begin);

        assert_eq!(rows[1].role, Some(Role::Prose));
        assert_eq!(&rows[1].text[rows[1].start..], "The input table.");
        assert!(rows[1].begin);
        assert!(rows[1].tagged);

        // ADR 22 makes the value of `\see` markup, although Doxygen renders it as a paragraph.
        assert_eq!(rows[2].role, Some(Role::Markup));
        assert!(rows[2].tagged);

        assert_eq!(rows[3].role, Some(Role::Code));
        assert_eq!(rows[4].role, Some(Role::Code));
        assert_eq!(rows[5].role, Some(Role::Code));
        assert_eq!(rows[7].role, Some(Role::Code));
    }

    #[test]
    fn handles_formulas_escaped_commands_and_inline_cleanup() {
        let tags = Tags::default();
        let mut rows = vec![
            row(1, r"Uses \f$ x^2 \f$ and \c name."),
            row(2, r"See \ref Reader::read and \link Foo the foo \endlink."),
            row(3, r"Is \b bold, \e italic, `\\c kept`, and \\server."),
            row(4, r"\unknown value"),
            row(5, "@unknown value"),
        ];
        read_doxygen(&mut rows, &tags);
        // `DocPara::handleCommand` of `docnode.cpp` keeps an unknown command of either sigil as a word of the text.
        assert_eq!(rows[3].role, None);
        assert_eq!(rows[4].role, None);

        let cleaned0 = applied(clean_doxygen, &rows[0].text, &rows[0].columns);
        assert_eq!(cleaned0.0, "Uses `x^2` and `name`.");
        assert_eq!(cleaned0.1.len(), cleaned0.0.len());

        let cleaned1 = applied(clean_doxygen, &rows[1].text, &rows[1].columns);
        assert_eq!(cleaned1.0, "See `Reader::read` and `Foo` the foo.");

        let cleaned2 = applied(clean_doxygen, &rows[2].text, &rows[2].columns);
        assert_eq!(cleaned2.0, r"Is bold, italic, `\\c kept`, and \server.");
    }

    #[test]
    fn cleans_unicode_text_with_matching_column_length() {
        let line = "See \u{03b1} \\c \u{03b2} and \\ref \u{03b3}.";
        let cols = places_of(line, 0);
        let (cleaned, out_cols) = applied(clean_doxygen, line, &cols);
        assert_eq!(cleaned, "See \u{03b1} `\u{03b2}` and `\u{03b3}`.");
        assert_eq!(out_cols.len(), cleaned.len());
    }

    #[test]
    fn each_block_command_closes_on_its_own_end_command() {
        for &(name, end) in BLOCKS {
            for sigil in ['@', '\\'] {
                let mut scanner = Scanner::new(&OPENER_RE, closer_of);
                scanner.split(&format!("{sigil}{name}"));
                assert!(scanner.is_open(), "{name} opens");
                if name != "startuml" {
                    scanner.split(&format!("body {sigil}{end}x {sigil}other {sigil}{end}1 {sigil}{end}_"));
                    assert!(scanner.is_open(), "{end} followed by a name character does not close {name}");
                }
                scanner.split(&format!("body {sigil}{end}, after"));
                assert!(!scanner.is_open(), "{end} closes {name}");
            }
        }
    }

    #[test]
    fn each_formula_mark_closes_on_its_own_mark() {
        for (open, close) in [("$", "$"), ("(", ")"), ("[", "]"), ("{x}{", "}")] {
            for sigil in ['@', '\\'] {
                let mut scanner = Scanner::new(&OPENER_RE, closer_of);
                scanner.split(&format!("{sigil}f{open} x"));
                assert!(scanner.is_open(), "{open} opens");
                scanner.split(&format!("y {sigil}f{close}z"));
                assert!(!scanner.is_open(), "{close} closes {open}");
            }
        }
    }

    mod doxygen_tests {
        use super::super::fixtures::{TestResult, block, prose_of, tags};
        use crate::text::Tags;

        const FILES: [&str; 8] = ["a.c", "a.h", "a.cpp", "a.hpp", "a.cc", "a.cxx", "a.hh", "a.hxx"];
        const STYLES: [&str; 4] = ["///", "//!", "/**", "/*!"];

        /// Checks the prose of a comment in each file extension and each comment style.
        fn check(lines: &[&str], expected: &[&str]) -> TestResult {
            for name in FILES {
                for style in STYLES {
                    let got = prose_of(name, &(block(style, lines) + "int f();\n"), &Tags::default())?;
                    assert_eq!(got, expected, "{name} {style} {lines:?}");
                }
            }
            Ok(())
        }

        #[test]
        fn the_head_of_each_command_is_not_prose_and_the_description_is() -> TestResult {
            let heads = [
                ("@brief ", "Reads a table."),
                ("\\brief ", "Reads a table."),
                ("@short ", "Reads a table."),
                ("@details ", "It reads each row."),
                ("@param x ", "The value."),
                ("\\param x ", "The value."),
                ("@param[in] x ", "The value."),
                ("@param[in,out] x ", "The value."),
                ("\\param[out] x ", "The value."),
                ("@param x,y ", "The values."),
                ("@tparam T ", "The type."),
                ("@retval 0 ", "On success."),
                ("@retval nullptr ", "If the row is missing."),
                ("@throw std::runtime_error ", "If the read fails."),
                ("@throws std::runtime_error ", "If the read fails."),
                ("@exception std::bad_alloc ", "If there is no memory."),
                ("@return ", "The count of rows."),
                ("\\returns ", "The count of rows."),
                ("@result ", "The count of rows."),
                ("@note ", "Careful here."),
                ("@warning ", "Careful here."),
                ("@attention ", "Careful here."),
                ("@remark ", "Careful here."),
                ("@pre ", "The table is open."),
                ("@post ", "The table is closed."),
                ("@invariant ", "The size is not negative."),
                ("@todo ", "Read the header too."),
                ("@bug ", "It fails for no rows."),
                ("@deprecated ", "Use the new reader."),
                ("@important ", "Close the table."),
                ("@arg ", "An item of a list."),
            ];
            for (head, description) in heads {
                check(&["Does a thing.", "", &format!("{head}{description}")], &["Does a thing.", description])?;
            }
            Ok(())
        }

        /// `commentscan.l` and `doc/commands.dox` give these commands an argument that fills the row, or none.
        /// The argument is a name, a declaration, a file, a pattern or an option.
        #[test]
        fn a_command_of_structure_is_not_prose() -> TestResult {
            let lines = [
                "@file reader.hpp",
                "\\class Reader include/reader.hpp",
                "@defgroup io",
                "@ingroup io",
                "@addtogroup io",
                "@fn int read(int x)",
                "@var int count",
                "@typedef int Count",
                "@namespace util",
                "@page intro",
                "@section usage",
                "@overload",
                "@cond internal",
                "@endcond",
                "@copydoc Other::read",
                "@anchor start",
                "@include{lineno} reader.cpp",
                "@snippet{lineno} reader.cpp read",
                "@includedoc reader.txt",
                "@snippetdoc reader.txt read",
                "@xmlinclude reader.xml",
                "@tableofcontents{html:2}",
                "@hideinitializer",
                "@{",
                "@}",
                "@xrefitem key \"head\" \"list\"",
                "@if (A && B)",
                "@endif",
                "@par",
                "@mainpage",
            ];
            for line in lines {
                check(&["Does a thing.", line], &["Does a thing."])?;
            }
            Ok(())
        }

        /// `commentscan.l` and `docnode.cpp` treat `@` and a backslash alike.
        /// A command that they do not know is a word of the text, unless the project declares it as `ALIASES` does.
        #[test]
        fn an_unknown_command_is_prose_with_either_sigil() -> TestResult {
            for line in [
                "@unknown value",
                "\\unknown value",
                "@hidden - exists only to reject",
                "@Override value",
                "@foo-bar x",
            ] {
                let expected = format!("Does a thing.\n{line}");
                check(&["Does a thing.", line], &[expected.as_str()])?;
            }
            Ok(())
        }

        #[test]
        fn a_code_block_is_code() -> TestResult {
            let blocks = [
                ("@code", "int x = 1;", "@endcode"),
                ("\\code", "int x = 1;", "\\endcode"),
                ("@code{.py}", "x = 1", "@endcode"),
                ("\\verbatim", "raw  text", "\\endverbatim"),
                ("\\dot", "digraph g { a -> b; }", "\\enddot"),
                ("@msc", "a => b;", "@endmsc"),
                ("@startuml", "A -> B", "@enduml"),
                ("\\f[", "x^2 + y^2", "\\f]"),
                ("\\f{align}{", "x &= 1", "\\f}"),
                ("\\htmlonly", "<b>x</b>", "\\endhtmlonly"),
                ("```", "int x = 1;", "```"),
                ("~~~{.cpp}", "int x = 1;", "~~~"),
            ];
            for (opener, content, closer) in blocks {
                check(
                    &["Does a thing.", "", opener, content, closer, "", "Then more."],
                    &["Does a thing.", "Then more."],
                )?;
            }
            Ok(())
        }

        #[test]
        fn an_indent_after_a_blank_line_is_markdown_code_and_in_a_tag_it_is_not() -> TestResult {
            check(&["Does a thing.", "", "    int x = 1;", "", "Then more."], &["Does a thing.", "Then more."])?;
            check(
                &["@param x the value that", "           the function reads."],
                &["the value that\n           the function reads."],
            )?;
            // Doxygen reads no `>>>` and no `$ ` as code.
            check(&["Does a thing.", "", "$ run the tool"], &["Does a thing.\n\n$ run the tool"])
        }

        #[test]
        fn the_code_of_a_command_that_ends_inside_a_line_is_dropped() -> TestResult {
            let text = block("/**", &["Does a thing.", "@code int x = 1;", "int y = 2; @endcode Then more."]);
            assert_eq!(prose_of("a.hpp", &text, &Tags::default())?, ["Does a thing.", "Then more."]);
            Ok(())
        }

        #[test]
        fn code_in_a_span_is_code() -> TestResult {
            check(
                &["Uses \\f$ x^2 \\f$ and \\c name and @p other, then \\a third."],
                &["Uses `x^2` and `name` and `other`, then third."],
            )?;
            check(
                &["See \\ref Reader::read \"the reader\" and \\link Foo the foo \\endlink."],
                &["See `Reader::read` \"the reader\" and `Foo` the foo."],
            )?;
            check(&["Is \\b bold, \\e italic and \\em more\\n."], &["Is bold, italic and more."])?;
            check(&["Keeps `\\c name` and a path \\\\server."], &["Keeps `\\c name` and a path \\server."])
        }

        #[test]
        fn a_label_and_a_tag_of_the_project_apply_in_every_format() -> TestResult {
            let config = tags(&["Guide:", "guide"], &["Returns:", "contract"]);
            let lines =
                ["Does a thing.", "Guide: guide/x.md", "@guide a/b.md", "Returns: the count.", "@contract the rule."];
            for (name, style) in [("a.hpp", "///"), ("a.cpp", "/**"), ("A.java", "/**"), ("a.kt", "/**")] {
                let text = block(style, &lines) + "int f();\n";
                assert_eq!(prose_of(name, &text, &config)?, ["Does a thing.", "the count.", "the rule."], "{name}");
            }
            Ok(())
        }

        #[test]
        fn a_member_after_code_is_a_description() -> TestResult {
            let text = "int x;  ///< The count of rows.\nint y;  //!< The size.\nint z; /**< The depth. */\n";
            assert_eq!(prose_of("a.cpp", text, &Tags::default())?, ["The count of rows.", "The size.", "The depth."]);
            Ok(())
        }

        #[test]
        fn a_comment_that_is_no_doc_comment_has_no_commands() -> TestResult {
            for (text, expected) in [
                ("// @param x the value\nint f();\n", "@param x the value"),
                ("/* @return the value */\nint f();\n", "@return the value"),
            ] {
                assert_eq!(prose_of("a.cpp", text, &Tags::default())?, [expected], "{text}");
            }
            Ok(())
        }

        #[test]
        fn a_tag_of_the_project_applies_in_a_doc_comment() -> TestResult {
            let text = "/// Does a thing.\n/// @contract the thing that the code\n/// holds.\nint f();\n";
            let config = tags(&[], &["contract"]);
            assert_eq!(prose_of("a.hpp", text, &config)?, ["Does a thing.", "the thing that the code\nholds."]);
            // Without the declaration the command is a word of the text, as in Doxygen without an `ALIASES` entry.
            assert_eq!(
                prose_of("a.hpp", text, &Tags::default())?,
                ["Does a thing.\n@contract the thing that the code\nholds."]
            );
            let config = tags(&["param"], &[]);
            assert_eq!(
                prose_of("a.hpp", "/// Does a thing.\n/// @param x the value.\nint f();\n", &config)?,
                ["Does a thing."]
            );
            Ok(())
        }

        /// `DocParamList::parse` of `docnode.cpp` and `<St_Param>` of `doctokenizer.l` put names before the text.
        /// A quoted name, a direction with blanks and a type before a variable are names too.
        #[test]
        fn the_names_of_a_param_come_before_its_text() -> TestResult {
            let heads = [
                "@param x, y ",
                "@param x ,y ",
                "@param x,y ",
                "@param \"a b\" ",
                "@param [in] x ",
                "@param[in , out] x ",
                "@param[out] x, y ",
                "@param int $x ",
                "@param A|B &$x ",
                "@retval a, b ",
                "@tparam T, U ",
                "\\param x ",
            ];
            for head in heads {
                check(&["Does a thing.", "", &format!("{head}The value.")], &["Does a thing.", "The value."])?;
            }
            // The first word that follows a blank is the text.
            check(&["@param x y z"], &["y z"])?;
            check(&["@param [x] y"], &["y"])
        }

        /// `commentscan.l` and `docnode.cpp` give these commands a text after a name or a condition.
        /// Doxygen renders that text as text.
        #[test]
        fn a_paragraph_or_a_text_after_a_command_is_prose() -> TestResult {
            let heads = [
                ("@subpage start ", "Starts here."),
                ("@anchor start ", "Then the text."),
                ("@if DEBUG ", "Then the text."),
                ("@if (A && B) ", "Then the text."),
                ("@ifnot DEBUG ", "Then the text."),
                ("@endif ", "Then the text."),
                ("@internal ", "Then the text."),
                ("@xrefitem key \"Heading\" \"List\" ", "The text."),
                ("@param x ", "The text."),
            ];
            for (head, text) in heads {
                check(&["Does a thing.", "", &format!("{head}{text}")], &["Does a thing.", text])?;
            }
            Ok(())
        }

        /// ADR 22 makes the value of these commands markup, as it did before the port, with all rows of its paragraph.
        /// Doxygen renders the paragraph as text (`handleSimpleSection` in `docnode.cpp`), but Tersely does not.
        #[test]
        fn the_value_of_a_command_is_markup_to_the_end_of_its_paragraph() -> TestResult {
            for head in ["@see", "@sa", "\\since", "@version", "@date", "@author", "@authors", "@copyright"] {
                check(
                    &["Does a thing.", "", &format!("{head} Other::read"), "  more of it", "", "Then more."],
                    &["Does a thing.", "Then more."],
                )?;
                check(
                    &["Does a thing.", &format!("{head} a"), "@return The count."],
                    &["Does a thing.", "The count."],
                )?;
            }
            Ok(())
        }

        /// `<SectionTitle>`, `<GroupDocArg2>` and `<PageDocArg2>` of `commentscan.l` read the title as text.
        /// Tersely gives it to Vale as a Markdown heading.
        #[test]
        fn a_title_is_a_markdown_heading() -> TestResult {
            let titles = [
                ("@section usage ", "# "),
                ("@subsection usage ", "## "),
                ("@subsubsection usage ", "### "),
                ("@paragraph usage ", "#### "),
                ("@page intro ", "# "),
                ("@page \"intro page\" ", "# "),
                ("@defgroup io ", "# "),
                ("@addtogroup io ", "# "),
                ("@weakgroup io ", "# "),
                ("@mainpage ", "# "),
                ("@name ", "# "),
                ("@par ", "# "),
                ("@requirement REQ-1 ", "# "),
            ];
            for (head, mark) in titles {
                check(
                    &["Does a thing.", "", &format!("{head}The title")],
                    &[format!("Does a thing.\n\n{mark}The title").as_str()],
                )?;
            }
            Ok(())
        }

        /// `<Comment>{B}*{CMD}[a-z_A-Z]+"{"[^}]*"}"` of `commentscan.l` makes options in braces part of the command.
        #[test]
        fn the_options_of_a_command_are_not_prose() -> TestResult {
            for line in
                ["@include{lineno} colour.cpp", "@snippet{lineno} colour.cpp colour", "@tableofcontents{html:2}"]
            {
                check(&["Does a thing.", line], &["Does a thing."])?;
            }
            Ok(())
        }

        /// `isCodeBlock` of `markdown.cpp` needs an indent of 4 columns beyond the row before the empty row.
        /// A list marker does not count in that indent.
        #[test]
        fn an_indent_makes_code_only_beyond_the_row_before_the_blank_row() -> TestResult {
            check(
                &["Does a thing.", "  Indented text.", "", "    A paragraph.", "", "Then more."],
                &["Does a thing.\n  Indented text.\n\n    A paragraph.\n\nThen more."],
            )?;
            check(
                &["Does a thing.", "  Indented text.", "", "      Code.", "", "Then more."],
                &["Does a thing.\n  Indented text.", "Then more."],
            )?;
            check(
                &["Does a thing.", "- An item.", "", "    A paragraph of the item.", "", "Then more."],
                &["Does a thing.\n- An item.\n\n    A paragraph of the item.\n\nThen more."],
            )?;
            check(
                &["Does a thing.", "- An item.", "", "      Code of the item.", "", "Then more."],
                &["Does a thing.\n- An item.", "Then more."],
            )?;
            // A row after an indented block with less indent ends the block.
            check(
                &["Does a thing.", "", "    Code.", "", "        More code.", "Then more."],
                &["Does a thing.", "Then more."],
            )
        }

        /// `isFencedCodeBlock` of `markdown.cpp` makes a fence code only if a run of the same length closes it.
        /// A longer run does not close it.
        #[test]
        fn a_fence_needs_a_run_of_the_same_length_to_close() -> TestResult {
            check(
                &["Does a thing.", "", "````", "```", "Code.", "````", "", "Then more."],
                &["Does a thing.", "Then more."],
            )?;
            check(
                &["Does a thing.", "", "```", "Code.", "", "Then more."],
                &["Does a thing.\n\n```\nCode.\n\nThen more."],
            )?;
            check(&["Does a thing.", "```cpp", "Code.", "``` Then more."], &["Does a thing.", "Then more."])
        }

        /// `<FormatBlock>` of `commentscan.l` ends a `@code` block at `@endcode` when no name character follows it.
        /// `@code1` starts a block, because the name of the command is `code`.
        #[test]
        fn a_block_ends_where_a_name_does_not_continue() -> TestResult {
            check(
                &["Does a thing.", "@code", "int x;", "@endcode1 int y;", "@endcode_x", "@endcode", "Then more."],
                &["Does a thing.", "Then more."],
            )?;
            check(&["Does a thing.", "@code1", "int x;", "@endcode", "Then more."], &["Does a thing.", "Then more."])?;
            check(
                &["Does a thing.", "@code_x", "int x;", "@endcode", "Then more."],
                &["Does a thing.\n@code_x\nint x;", "Then more."],
            )
        }
    }
}

/// Reads a source text with the classifier of a check and returns its prose, for the tests of the format readers.
#[cfg(test)]
pub(crate) mod fixtures {
    use std::collections::BTreeSet;

    use crate::comments::classify::{Classified, classify, mark_code, own_code_lines};
    use crate::comments::doc_formats::DocStyle;
    use crate::comments::extract::{comments_of, language_of};
    use crate::text::Tags;

    pub(crate) type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

    /// Returns the project tags of a configuration: the line tags and the paragraph tags.
    pub(crate) fn tags(line: &[&str], paragraph: &[&str]) -> Tags {
        Tags::new(line.iter().copied(), paragraph.iter().copied())
    }

    /// Returns the classified comments of the file `name`.
    pub(crate) fn classified_of(name: &str, text: &str, tags: &Tags) -> TestResult<Classified> {
        let lines: Vec<String> = text.lines().map(str::to_string).collect();
        let mut comments = comments_of(name, text).ok_or_else(|| format!("no comments are read in {name}"))?;
        let language = language_of(name);
        let style = DocStyle::default();
        let own = own_code_lines(&lines, &comments, language, style);
        mark_code(&mut comments, &own);
        Ok(classify(&lines, &comments, &BTreeSet::new(), tags, language, style))
    }

    /// Returns the trimmed text of each prose segment of the file `name`.
    pub(crate) fn prose_of(name: &str, text: &str, tags: &Tags) -> TestResult<Vec<String>> {
        let classified = classified_of(name, text, tags)?;
        Ok(classified.segments.iter().map(|segment| segment.text().trim().to_string()).collect())
    }

    /// Returns a doc comment of a style: `///`, `//!`, `/**` or `/*!`.
    pub(crate) fn block(style: &str, lines: &[&str]) -> String {
        if style == "///" || style == "//!" {
            return lines.iter().map(|line| format!("{style} {line}").trim_end().to_string() + "\n").collect();
        }
        let body: String = lines.iter().map(|line| format!(" * {line}").trim_end().to_string() + "\n").collect();
        format!("{style}\n{body} */\n")
    }
}
