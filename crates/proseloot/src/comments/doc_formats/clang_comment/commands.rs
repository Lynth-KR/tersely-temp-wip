// SPDX-License-Identifier: MIT AND Apache-2.0 WITH LLVM-exception
//! The table of the commands of the comment parser of Clang, and the names of its HTML tags.
//!
//! This file ports `CommentCommands.td`, `CommentCommandTraits.h`, `CommentCommandTraits.cpp` and `CommentHTMLTags.td`
//! of `clang/include/clang/AST` and `clang/lib/AST` of LLVM at the tag `llvmorg-23.1.7`.
//! The original files are under the Apache License v2.0 with LLVM Exceptions.
//! proseloot changed this port:
//! - The table is a Rust array, and a lookup by name replaces the generated `getBuiltinCommandInfo`.
//! - It keeps the fields that a role needs.
//!   The flags that only the checks of `CommentSema.cpp` read are out.
//!   These are `IsBriefCommand`, `IsReturnsCommand`, `IsDeprecatedCommand`, `IsHeaderfileCommand`,
//!   `IsEmptyParagraphAllowed`, `IsDeclarationCommand`, `IsFunctionDeclarationCommand`, `IsRecordLikeDetailCommand` and
//!   `IsRecordLikeDeclarationCommand`.
//! - `getTypoCorrectCommandInfo` and the registered commands (`registerBlockCommand`, `registerUnknownCommand`) are
//!   out.
//!   Doxygen corrects no typo, and a command that the table lacks is a word of the text.
//! - `\parblock`, `\internal` and `\secreflist` are marks (block commands) and not verbatim blocks.
//!   Doxygen reads the text between their marks as text.
//! - `\link` takes a word and `\endlink` ends nothing, as the manual of Doxygen shows.
//!   The `\link ... /link` and `\textblock ... /textblock` of `HeaderDoc` are out.
//! - `\subpage` is an inline command with one word, because the manual of Doxygen shows it inside a sentence.
//! - The second part of the table holds the commands that the manual of Doxygen lists and Clang lacks.

use std::collections::HashMap;
use std::sync::LazyLock;

#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is a property of `CommandInfo` in `CommentCommandTraits.h`"
)]
/// A command of the table, with the properties that decide how the parser reads the text after it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct CommandInfo {
    pub(crate) name: &'static str,
    /// This is the name of the command that ends a verbatim block.
    pub(crate) end_name: &'static str,
    /// This is the number of words that a block or an inline command takes (`NumArgs`).
    /// `\param` and `\tparam` have a parser of their own.
    pub(crate) num_args: usize,
    pub(crate) is_inline: bool,
    pub(crate) is_block: bool,
    pub(crate) is_param: bool,
    pub(crate) is_tparam: bool,
    pub(crate) is_throws: bool,
    pub(crate) is_par: bool,
    pub(crate) is_verbatim_block: bool,
    pub(crate) is_verbatim_block_end: bool,
    pub(crate) is_verbatim_line: bool,
}

const BASE: CommandInfo = CommandInfo {
    name: "",
    end_name: "",
    num_args: 0,
    is_inline: false,
    is_block: false,
    is_param: false,
    is_tparam: false,
    is_throws: false,
    is_par: false,
    is_verbatim_block: false,
    is_verbatim_block_end: false,
    is_verbatim_line: false,
};

/// Follows `class InlineCommand` with one word.
const fn inline(name: &'static str) -> CommandInfo {
    CommandInfo { name, num_args: 1, is_inline: true, ..BASE }
}

/// Follows `class PropertyCommand`, an inline command without a word.
const fn property(name: &'static str) -> CommandInfo {
    CommandInfo { name, is_inline: true, ..BASE }
}

/// Follows `class BlockCommand`.
const fn block(name: &'static str) -> CommandInfo {
    CommandInfo { name, is_block: true, ..BASE }
}

const fn block_args(name: &'static str, num_args: usize) -> CommandInfo {
    CommandInfo { name, is_block: true, num_args, ..BASE }
}

/// Follows `multiclass VerbatimBlockCommand`, with the begin command and the end command that closes it.
const fn verbatim(name: &'static str, end_name: &'static str) -> [CommandInfo; 2] {
    [
        CommandInfo { name, end_name, is_verbatim_block: true, ..BASE },
        CommandInfo { name: end_name, is_verbatim_block_end: true, ..BASE },
    ]
}

/// Follows `class VerbatimLineCommand`.
const fn line(name: &'static str) -> CommandInfo {
    CommandInfo { name, is_verbatim_line: true, ..BASE }
}

const VERBATIM_PAIRS: [[CommandInfo; 2]; 17] = [
    verbatim("code", "endcode"),
    verbatim("verbatim", "endverbatim"),
    verbatim("docbookonly", "enddocbookonly"),
    verbatim("htmlonly", "endhtmlonly"),
    verbatim("latexonly", "endlatexonly"),
    verbatim("xmlonly", "endxmlonly"),
    verbatim("manonly", "endmanonly"),
    verbatim("rtfonly", "endrtfonly"),
    verbatim("dot", "enddot"),
    verbatim("msc", "endmsc"),
    verbatim("startuml", "enduml"),
    verbatim("mermaid", "endmermaid"),
    // These three commands have special support in `Lexer::lexCommentText` to recognize their names.
    verbatim("f(", "f)"),
    verbatim("f[", "f]"),
    verbatim("f{", "f}"),
    [CommandInfo { name: "f$", end_name: "f$", is_verbatim_block: true, ..BASE }, BASE],
    // These are marks of blocks whose text is text, as the header of this file says.
    [block("parblock"), block("endparblock")],
];

const MARKS: [CommandInfo; 4] = [block("internal"), block("endinternal"), block("secreflist"), block("endsecreflist")];

const SINGLE: &[CommandInfo] = &[
    // The commands of `InlineCommand`.
    inline("b"),
    inline("c"),
    inline("p"),
    inline("a"),
    inline("e"),
    CommandInfo { name: "n", is_inline: true, ..BASE },
    inline("em"),
    inline("emoji"),
    inline("anchor"),
    inline("ref"),
    inline("refitem"),
    inline("cite"),
    inline("copybrief"),
    inline("copydetails"),
    inline("copydoc"),
    inline("extends"),
    inline("implements"),
    inline("memberof"),
    inline("relates"),
    inline("related"),
    inline("relatesalso"),
    inline("relatedalso"),
    inline("subpage"),
    inline("link"),
    property("endlink"),
    // The commands of `BlockCommand`.
    block("brief"),
    block("short"),
    block("details"),
    block("returns"),
    block("return"),
    block("result"),
    CommandInfo { name: "param", is_block: true, is_param: true, ..BASE },
    CommandInfo { name: "tparam", is_block: true, is_tparam: true, ..BASE },
    CommandInfo { name: "templatefield", is_block: true, is_tparam: true, ..BASE },
    CommandInfo { name: "throws", is_block: true, is_throws: true, num_args: 1, ..BASE },
    CommandInfo { name: "throw", is_block: true, is_throws: true, num_args: 1, ..BASE },
    CommandInfo { name: "exception", is_block: true, is_throws: true, num_args: 1, ..BASE },
    block("deprecated"),
    block("headerfile"),
    block("arg"),
    block("attention"),
    block("author"),
    block("authors"),
    block("bug"),
    block("copyright"),
    block("date"),
    block("invariant"),
    block("li"),
    block("note"),
    CommandInfo { name: "par", is_block: true, is_par: true, num_args: 1, ..BASE },
    block("post"),
    block("pre"),
    block("remark"),
    block("remarks"),
    block_args("retval", 1),
    block("sa"),
    block("see"),
    block("since"),
    block("test"),
    block("todo"),
    block("version"),
    block("warning"),
    block_args("xrefitem", 3),
    block("abstract"),
    block("classdesign"),
    block("coclass"),
    block("dependency"),
    block("discussion"),
    block("helper"),
    block("helperclass"),
    block("helps"),
    block("instancesize"),
    block("ownership"),
    block("performance"),
    block("security"),
    block("seealso"),
    block("superclass"),
    // The commands of `VerbatimLineCommand`.
    line("defgroup"),
    line("ingroup"),
    line("addtogroup"),
    line("weakgroup"),
    line("name"),
    line("dir"),
    line("file"),
    line("section"),
    line("subsection"),
    line("subsubsection"),
    line("paragraph"),
    line("tableofcontents"),
    line("page"),
    line("mainpage"),
    line("addindex"),
    line("docbookinclude"),
    line("dontinclude"),
    line("example"),
    line("htmlinclude"),
    line("include"),
    line("maninclude"),
    line("latexinclude"),
    line("rtfinclude"),
    line("snippet"),
    line("verbinclude"),
    line("xmlinclude"),
    line("image"),
    line("dotfile"),
    line("mscfile"),
    line("diafile"),
    line("line"),
    line("skip"),
    line("skipline"),
    line("until"),
    line("noop"),
    line("if"),
    line("ifnot"),
    line("else"),
    line("elseif"),
    line("endif"),
    line("cond"),
    line("endcond"),
    // The commands of `PropertyCommand`.
    property("callgraph"),
    property("hidecallgraph"),
    property("callergraph"),
    property("hidecallergraph"),
    property("showinitializer"),
    property("hideinitializer"),
    property("showrefby"),
    property("hiderefby"),
    property("showrefs"),
    property("hiderefs"),
    property("private"),
    property("protected"),
    property("public"),
    property("pure"),
    property("static"),
    property("nosubgrouping"),
    property("privatesection"),
    property("protectedsection"),
    property("publicsection"),
    // The commands of `DeclarationVerbatimLineCommand` and the record-like declarations, as verbatim line commands.
    line("concept"),
    line("def"),
    line("fn"),
    line("idlexcept"),
    line("namespace"),
    line("overload"),
    line("property"),
    line("typedef"),
    line("var"),
    line("class"),
    line("interface"),
    line("protocol"),
    line("struct"),
    line("union"),
    line("category"),
    line("template"),
    line("function"),
    line("functiongroup"),
    line("method"),
    line("methodgroup"),
    line("callback"),
    line("const"),
    line("constant"),
    line("enum"),
    // The commands that the manual of Doxygen lists and Clang lacks.
    block("important"),
    block("subparagraph"),
    block("subsubparagraph"),
    block_args("field", 1),
    block_args("qualifier", 1),
    block_args("satisfies", 1),
    block_args("verifies", 1),
    block_args("requirement", 1),
    line("raisewarning"),
    line("showdate"),
    line("fileinfo"),
    line("module"),
    line("package"),
    line("record"),
    line("includedoc"),
    line("snippetdoc"),
    line("includelineno"),
    line("snippetlineno"),
    line("mermaidfile"),
    line("plantumlfile"),
    line("doxyconfig"),
    property("lineinfo"),
    property("collaborationgraph"),
    property("hidecollaborationgraph"),
    property("directorygraph"),
    property("hidedirectorygraph"),
    property("hidegroupgraph"),
    property("includedbygraph"),
    property("hideincludedbygraph"),
    property("includegraph"),
    property("hideincludegraph"),
    property("inheritancegraph"),
    property("hideinheritancegraph"),
    property("showenumvalues"),
    property("hideenumvalues"),
    property("showinlinesource"),
    property("hideinlinesource"),
];

static TABLE: LazyLock<HashMap<&'static str, CommandInfo>> = LazyLock::new(|| {
    let mut table = HashMap::new();
    for info in SINGLE.iter().chain(MARKS.iter()).chain(VERBATIM_PAIRS.iter().flatten()) {
        if !info.name.is_empty() {
            table.insert(info.name, *info);
        }
    }
    table
});

/// Returns the command of `name`, as `CommandTraits::getCommandInfoOrNULL` does.
pub(crate) fn command_named(name: &str) -> Option<&'static CommandInfo> {
    TABLE.get(name)
}

/// These are the names of the tags of `CommentHTMLTags.td`.
const HTML_TAGS: &[&str] = &[
    "em",
    "strong",
    "tt",
    "i",
    "b",
    "big",
    "small",
    "strike",
    "s",
    "u",
    "font",
    "a",
    "hr",
    "div",
    "span",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "code",
    "blockquote",
    "sub",
    "sup",
    "img",
    "p",
    "br",
    "pre",
    "ins",
    "del",
    "ul",
    "ol",
    "li",
    "dl",
    "dt",
    "dd",
    "table",
    "caption",
    "thead",
    "tfoot",
    "tbody",
    "colgroup",
    "col",
    "tr",
    "th",
    "td",
    "summary",
    "details",
    "mark",
    "figure",
    "figcaption",
];

/// Reports whether `name` is a tag that `isHTMLTagName` knows.
pub(crate) fn is_html_tag_name(name: &[u8]) -> bool {
    HTML_TAGS.iter().any(|tag| tag.as_bytes() == name)
}
