// SPDX-License-Identifier: MIT
//! Reader for Doxygen comments in C and C++ (`///`, `//!`, `/** */`, and `/*! */`).

use std::collections::HashSet;
use std::sync::OnceLock;

use fancy_regex::{Captures as FancyCaptures, Regex as FancyRegex};
use regex::Regex;

use crate::comments::doc_formats::commonmark::MarkdownCode;
use crate::comments::doc_formats::inline::{
    Closer, Edit, Scanner, apply_spans, head_end, outside_spans, skip_spaces, skip_word, trim_stop,
};
use crate::comments::doc_formats::{DocFormat, DocStyle, Role, Row};
use crate::comments::extract::Language;
use crate::text::{Tags, match_tag};

const INLINE_COMMANDS: &[&str] = &["a", "b", "c", "cite", "e", "em", "emoji", "link", "endlink", "n", "p", "ref"];

const LINE_WORDS: &str = "\
addindex addtogroup anchor author authors callergraph callgraph category class collaborationgraph concept \
copybrief copydetails copydoc copyright cond date def defgroup diafile dir directorygraph docbookinclude \
dontinclude dotfile doxyconfig else elseif endcond endif endinternal endparblock enum example extends file \
fileinfo fn groupgraph headerfile hidecallergraph hidecallgraph hidecollaborationgraph hidedirectorygraph \
hideenumvalues hidegroupgraph hideincludedbygraph hideincludegraph hideinheritancegraph hideinitializer \
hideinlinesource hiderefby hiderefs htmlinclude ianchor idlexcept if ifile ifnot iline image implements include \
includedbygraph includegraph includelineno ingroup inherit inheritancegraph interface internal iprefix iraise \
latexinclude line lineinfo mainpage maninclude memberof module mscfile mermaidfile name namespace noop \
nosubgrouping overload package page par paragraph parblock plantumlfile private privatesection property \
protected protectedsection protocol public publicsection pure qualifier raisewarning record refitem related \
relatedalso relates relatesalso requirement rtfinclude sa satisfies secreflist section see showdate \
showenumvalues showinitializer showinlinesource showrefby showrefs since skip skipline snippet snippetlineno \
static struct subpage subparagraph subsection subsubparagraph subsubsection tableofcontents typedef union until \
var verbinclude verifies version vhdlflow weakgroup xrefitem inheritdoc endsecreflist";

const BLOCK_NAMES: &[&str] = &[
    "code",
    "icode",
    "verbatim",
    "iverbatim",
    "dot",
    "msc",
    "mermaid",
    "htmlonly",
    "latexonly",
    "manonly",
    "rtfonly",
    "docbookonly",
    "xmlonly",
    "iliteral",
    "startuml",
];

fn line_commands() -> &'static HashSet<&'static str> {
    static SET: OnceLock<HashSet<&'static str>> = OnceLock::new();
    SET.get_or_init(|| LINE_WORDS.split_whitespace().collect())
}

fn prose_command_words(name: &str) -> Option<usize> {
    match name {
        "param" | "tparam" | "retval" | "throw" | "throws" | "exception" => Some(1),
        "brief" | "short" | "details" | "return" | "returns" | "result" | "pre" | "post" | "invariant" | "note"
        | "warning" | "attention" | "remark" | "remarks" | "important" | "todo" | "bug" | "test" | "deprecated"
        | "arg" | "li" => Some(0),
        _ => None,
    }
}

fn opener_re() -> &'static FancyRegex {
    static RE: OnceLock<FancyRegex> = OnceLock::new();
    RE.get_or_init(|| {
        let blocks = BLOCK_NAMES.join("|");
        let pattern = format!(
            r"(?<![@\\])[@\\](?:(?P<block>{blocks})(?![A-Za-z])(?:\{{[^}}\n]*\}})?|f(?P<formula>[$(\[]|\{{[^}}\n]+\}}\{{?))"
        );
        crate::compile_fancy_regex(&pattern)
    })
}

fn block_end_re(block: &str) -> Option<&'static FancyRegex> {
    match block {
        "code" => {
            static RE: OnceLock<FancyRegex> = OnceLock::new();
            Some(RE.get_or_init(|| crate::compile_fancy_regex(r"[@\\]endcode(?![A-Za-z])")))
        }
        "icode" => {
            static RE: OnceLock<FancyRegex> = OnceLock::new();
            Some(RE.get_or_init(|| crate::compile_fancy_regex(r"[@\\]endicode(?![A-Za-z])")))
        }
        "verbatim" => {
            static RE: OnceLock<FancyRegex> = OnceLock::new();
            Some(RE.get_or_init(|| crate::compile_fancy_regex(r"[@\\]endverbatim(?![A-Za-z])")))
        }
        "iverbatim" => {
            static RE: OnceLock<FancyRegex> = OnceLock::new();
            Some(RE.get_or_init(|| crate::compile_fancy_regex(r"[@\\]endiverbatim(?![A-Za-z])")))
        }
        "dot" => {
            static RE: OnceLock<FancyRegex> = OnceLock::new();
            Some(RE.get_or_init(|| crate::compile_fancy_regex(r"[@\\]enddot(?![A-Za-z])")))
        }
        "msc" => {
            static RE: OnceLock<FancyRegex> = OnceLock::new();
            Some(RE.get_or_init(|| crate::compile_fancy_regex(r"[@\\]endmsc(?![A-Za-z])")))
        }
        "mermaid" => {
            static RE: OnceLock<FancyRegex> = OnceLock::new();
            Some(RE.get_or_init(|| crate::compile_fancy_regex(r"[@\\]endmermaid(?![A-Za-z])")))
        }
        "htmlonly" => {
            static RE: OnceLock<FancyRegex> = OnceLock::new();
            Some(RE.get_or_init(|| crate::compile_fancy_regex(r"[@\\]endhtmlonly(?![A-Za-z])")))
        }
        "latexonly" => {
            static RE: OnceLock<FancyRegex> = OnceLock::new();
            Some(RE.get_or_init(|| crate::compile_fancy_regex(r"[@\\]endlatexonly(?![A-Za-z])")))
        }
        "manonly" => {
            static RE: OnceLock<FancyRegex> = OnceLock::new();
            Some(RE.get_or_init(|| crate::compile_fancy_regex(r"[@\\]endmanonly(?![A-Za-z])")))
        }
        "rtfonly" => {
            static RE: OnceLock<FancyRegex> = OnceLock::new();
            Some(RE.get_or_init(|| crate::compile_fancy_regex(r"[@\\]endrtfonly(?![A-Za-z])")))
        }
        "docbookonly" => {
            static RE: OnceLock<FancyRegex> = OnceLock::new();
            Some(RE.get_or_init(|| crate::compile_fancy_regex(r"[@\\]enddocbookonly(?![A-Za-z])")))
        }
        "xmlonly" => {
            static RE: OnceLock<FancyRegex> = OnceLock::new();
            Some(RE.get_or_init(|| crate::compile_fancy_regex(r"[@\\]endxmlonly(?![A-Za-z])")))
        }
        "iliteral" => {
            static RE: OnceLock<FancyRegex> = OnceLock::new();
            Some(RE.get_or_init(|| crate::compile_fancy_regex(r"[@\\]endiliteral(?![A-Za-z])")))
        }
        "startuml" => {
            static RE: OnceLock<FancyRegex> = OnceLock::new();
            Some(RE.get_or_init(|| crate::compile_fancy_regex(r"[@\\]enduml(?![A-Za-z])")))
        }
        _ => None,
    }
}

fn formula_end_re(mark: char) -> Option<&'static Regex> {
    match mark {
        '$' => {
            static RE: OnceLock<Regex> = OnceLock::new();
            Some(RE.get_or_init(|| crate::compile_regex(r"[@\\]f\$")))
        }
        '(' => {
            static RE: OnceLock<Regex> = OnceLock::new();
            Some(RE.get_or_init(|| crate::compile_regex(r"[@\\]f\)")))
        }
        '[' => {
            static RE: OnceLock<Regex> = OnceLock::new();
            Some(RE.get_or_init(|| crate::compile_regex(r"[@\\]f\]")))
        }
        '{' => {
            static RE: OnceLock<Regex> = OnceLock::new();
            Some(RE.get_or_init(|| crate::compile_regex(r"[@\\]f\}")))
        }
        _ => None,
    }
}

fn is_trailing_doc(text: &str) -> Option<usize> {
    if text.starts_with('<')
        && !text.as_bytes().get(1).is_some_and(|b| b.is_ascii_alphabetic() || matches!(b, b'/' | b'!'))
    {
        Some(skip_spaces(text, 1))
    } else {
        None
    }
}

fn clean_re() -> &'static FancyRegex {
    static RE: OnceLock<FancyRegex> = OnceLock::new();
    RE.get_or_init(|| {
        let pattern = [
            r"(?P<code>[@\\](?:c|p|a)\s+(?=\S))",
            r"(?P<link>[@\\](?:ref|link)\s+(?=\S))",
            r"(?P<end>\s*[@\\]endlink(?![A-Za-z]))",
            r"(?P<drop>[@\\](?:(?:b|e|em|n)(?![A-Za-z])[ \t]*|(?:emoji|cite)\s+\S+))",
            r#"(?P<escape>[@\\]([@\\&$#<>%"|.]|::|---?))"#,
            r"(?P<language>[@\\]~[A-Za-z-]*)",
        ]
        .join("|");
        crate::compile_fancy_regex(&pattern)
    })
}

fn closer_of(found: &FancyCaptures<'_, str>) -> Option<Closer> {
    if let Some(block) = found.name("block") {
        return block_end_re(block.as_str()).map(Closer::Pattern);
    }
    let mark = found.name("formula")?.as_str().chars().next()?;
    formula_end_re(mark).map(Closer::Plain)
}

/// Classifies each row of a Doxygen comment block as prose, markup, or code.
pub(crate) fn read_doxygen(rows: &mut [Row], tags: &Tags) {
    let mut scanner = Scanner::new(opener_re(), closer_of);
    let mut markdown = MarkdownCode::plain();
    for (index, row) in rows.iter_mut().enumerate() {
        if row.role.is_some() {
            continue;
        }
        if !scanner.is_open() && markdown.reads(row, true) {
            row.role = Some(Role::Code);
            continue;
        }
        if row.blank() {
            continue;
        }
        if scanner.is_open() || row.text.contains(['@', '\\']) {
            let spans = scanner.split(&row.text);
            if !spans.is_empty() {
                apply_spans(row, &spans);
                if row.role.is_some() {
                    continue;
                }
            }
        }
        if index == 0
            && let Some(start) = is_trailing_doc(&row.text)
        {
            row.decide(Role::Prose, start, true, false);
            continue;
        }
        read_command(row, tags);
    }
}

fn read_command(row: &mut Row, tags: &Tags) {
    let Some((sigil, name, end)) = match_tag(&row.text) else {
        return;
    };
    if tags.line.contains(&name) || tags.paragraph.contains(&name) || INLINE_COMMANDS.contains(&name.as_str()) {
        return;
    }
    if let Some(words) = prose_command_words(&name) {
        let start = head_end(&row.text, end, words);
        row.decide(Role::Prose, start, true, true);
    } else if line_commands().contains(name.as_str()) || sigil == '@' {
        row.decide(Role::Markup, 0, false, true);
    }
}

/// Removes inline Doxygen commands from prose while preserving backtick spans and source columns.
pub(crate) fn clean_doxygen(text: &str, columns: &[Option<usize>]) -> (String, Vec<Option<usize>>) {
    if !text.contains(['@', '\\']) {
        return (text.to_string(), columns.to_vec());
    }
    let mut edit = Edit::new(text, columns);
    for caps in outside_spans(text, clean_re()) {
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

/// Format reader for C and C++ Doxygen comments.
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

    fn clean(&self, text: &str, columns: &[Option<usize>]) -> (String, Vec<Option<usize>>) {
        clean_doxygen(text, columns)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(number: usize, text: &str) -> Row {
        let cols = (0..text.chars().count()).map(Some).collect();
        Row::new(number, text.to_string(), cols, "///".to_string())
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
        ];
        read_doxygen(&mut rows, &tags);
        assert_eq!(rows[3].role, None);

        let cleaned0 = clean_doxygen(&rows[0].text, &rows[0].columns);
        assert_eq!(cleaned0.0, "Uses `x^2` and `name`.");
        assert_eq!(cleaned0.1.len(), cleaned0.0.chars().count());

        let cleaned1 = clean_doxygen(&rows[1].text, &rows[1].columns);
        assert_eq!(cleaned1.0, "See `Reader::read` and `Foo` the foo.");

        let cleaned2 = clean_doxygen(&rows[2].text, &rows[2].columns);
        assert_eq!(cleaned2.0, r"Is bold, italic, `\\c kept`, and \server.");
    }

    #[test]
    fn cleans_unicode_text_with_matching_column_length() {
        let line = "See \u{03b1} \\c \u{03b2} and \\ref \u{03b3}.";
        let cols: Vec<Option<usize>> = (0..line.chars().count()).map(Some).collect();
        let (cleaned, out_cols) = clean_doxygen(line, &cols);
        assert_eq!(cleaned, "See \u{03b1} `\u{03b2}` and `\u{03b3}`.");
        assert_eq!(out_cols.len(), cleaned.chars().count());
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

        #[test]
        fn a_command_of_structure_is_not_prose() -> TestResult {
            let lines = [
                "@file reader.hpp",
                "\\class Reader include/reader.hpp",
                "@defgroup io Input and output",
                "@ingroup io",
                "@addtogroup io",
                "@fn int read(int x)",
                "@var int count",
                "@typedef int Count",
                "@namespace util",
                "@page intro The introduction",
                "@section usage The usage",
                "@see Other::read",
                "@sa read",
                "@author A Person",
                "@since 1.2",
                "@version 2",
                "@date 2026",
                "@copyright MIT",
                "@overload",
                "@cond internal",
                "@endcond",
                "@copydoc Other::read",
                "@par Example",
                "@anchor start",
                "@unknown value",
            ];
            for line in lines {
                check(&["Does a thing.", line], &["Does a thing."])?;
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
                &["Uses `x^2` and `name` and `other`, then `third`."],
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
            let config = tags(&["Guide:", "@guide"], &["Returns:", "contract"]);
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
            assert_eq!(prose_of("a.hpp", text, &Tags::default())?, ["Does a thing.", "holds."]);
            let config = tags(&["param"], &[]);
            assert_eq!(
                prose_of("a.hpp", "/// Does a thing.\n/// @param x the value.\nint f();\n", &config)?,
                ["Does a thing."]
            );
            Ok(())
        }
    }
}

/// Reads a source text with the classifier of a check and returns its prose, for the tests of the format readers.
#[cfg(test)]
pub(crate) mod fixtures {
    use std::collections::HashSet;

    use crate::comments::classify::{Classified, classify, mark_code, own_code_lines};
    use crate::comments::doc_formats::DocStyle;
    use crate::comments::extract::{comments_of, language_of};
    use crate::document::splitlines;
    use crate::text::Tags;

    pub(crate) type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

    /// Returns the project tags of a configuration: the line tags and the paragraph tags.
    pub(crate) fn tags(line: &[&str], paragraph: &[&str]) -> Tags {
        Tags {
            line: line.iter().map(ToString::to_string).collect(),
            paragraph: paragraph.iter().map(ToString::to_string).collect(),
        }
    }

    /// Returns the classified comments of the file `name`.
    pub(crate) fn classified_of(name: &str, text: &str, tags: &Tags) -> TestResult<Classified> {
        let lines: Vec<String> = splitlines(text).into_iter().map(str::to_string).collect();
        let mut comments = comments_of(name, text).ok_or_else(|| format!("no comments are read in {name}"))?;
        let language = language_of(name);
        let style = DocStyle::default();
        let own = own_code_lines(&lines, &comments, language, style);
        mark_code(&mut comments, &own);
        Ok(classify(&lines, &comments, &HashSet::new(), tags, language, style))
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
