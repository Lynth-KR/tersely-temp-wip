// SPDX-License-Identifier: MIT AND Apache-2.0 WITH LLVM-exception
//! This is the table of the commands of the comment parser of Clang.
//!
//! This file ports `clang/include/clang/AST/CommentCommands.td` of LLVM 23.1.7.
//! The original file is under the Apache License v2.0 with LLVM Exceptions, and Tersely changed it.
//! The table is a Rust array, and a lookup by name replaces the generated `getBuiltinCommandInfo`.
//! It retains the properties that set where the arguments of a command end.
//! It omits the flags that only the checks of `CommentSema.cpp` read.

/// This enum is the class of a command in `CommentCommands.td`, which sets what the parser reads after its name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Class {
    /// This variant represents `InlineCommand` and `PropertyCommand`.
    /// The command accepts `num_args` words, and the paragraph continues.
    Inline,
    /// This variant represents `BlockCommand`.
    /// The command accepts `num_args` words and then a paragraph.
    Block,
    /// This variant represents `VerbatimBlockCommand`.
    /// The text up to the end command `end`, with the marker of the begin command, is the body of the command.
    VerbatimBlock { end: &'static str },
    /// This variant represents the end command of a verbatim block.
    VerbatimBlockEnd,
    /// This variant represents `VerbatimLineCommand`.
    /// The rest of its line is its text.
    VerbatimLine,
}

/// This enum is how the parser of Clang reads the arguments of a block command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ArgKind {
    /// The parser reads `num_args` words with `parseCommandArgs`.
    Words,
    /// For a command that has `IsParamCommand`, the parser reads a direction in brackets and a name.
    Param,
    /// For a command that has `IsTParamCommand`, the parser reads a name.
    TParam,
    /// For a command that has `IsThrowsCommand`, the parser reads a type with its template arguments.
    Throws,
    /// For a command that has `IsParCommand`, the parser reads a heading.
    Par,
}

/// This struct is a command of the table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Info {
    pub(super) name: &'static str,
    pub(super) class: Class,
    /// This field corresponds to `NumArgs`.
    pub(super) num_args: usize,
    pub(super) arg_kind: ArgKind,
}

const BASE: Info = Info { name: "", class: Class::Inline, num_args: 0, arg_kind: ArgKind::Words };

const fn inline(name: &'static str) -> Info {
    Info { name, num_args: 1, ..BASE }
}

const fn property(name: &'static str) -> Info {
    Info { name, ..BASE }
}

const fn block(name: &'static str) -> Info {
    Info { name, class: Class::Block, ..BASE }
}

const fn verbatim(name: &'static str, end: &'static str) -> Info {
    Info { name, class: Class::VerbatimBlock { end }, ..BASE }
}

const fn verbatim_end(name: &'static str) -> Info {
    Info { name, class: Class::VerbatimBlockEnd, ..BASE }
}

const fn line(name: &'static str) -> Info {
    Info { name, class: Class::VerbatimLine, ..BASE }
}

const TABLE: &[Info] = &[
    inline("b"),
    inline("c"),
    inline("p"),
    inline("a"),
    inline("e"),
    Info { name: "n", ..BASE },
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
    block("brief"),
    block("short"),
    block("details"),
    block("returns"),
    block("return"),
    block("result"),
    Info { name: "param", class: Class::Block, arg_kind: ArgKind::Param, ..BASE },
    Info { name: "tparam", class: Class::Block, arg_kind: ArgKind::TParam, ..BASE },
    Info { name: "templatefield", class: Class::Block, arg_kind: ArgKind::TParam, ..BASE },
    Info { name: "throws", class: Class::Block, arg_kind: ArgKind::Throws, num_args: 1 },
    Info { name: "throw", class: Class::Block, arg_kind: ArgKind::Throws, num_args: 1 },
    Info { name: "exception", class: Class::Block, arg_kind: ArgKind::Throws, num_args: 1 },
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
    Info { name: "par", class: Class::Block, arg_kind: ArgKind::Par, num_args: 1 },
    block("post"),
    block("pre"),
    block("remark"),
    block("remarks"),
    Info { name: "retval", class: Class::Block, num_args: 1, ..BASE },
    block("sa"),
    block("see"),
    block("since"),
    block("test"),
    block("todo"),
    block("version"),
    block("warning"),
    Info { name: "xrefitem", class: Class::Block, num_args: 3, ..BASE },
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
    verbatim("code", "endcode"),
    verbatim_end("endcode"),
    verbatim("verbatim", "endverbatim"),
    verbatim_end("endverbatim"),
    verbatim("docbookonly", "enddocbookonly"),
    verbatim_end("enddocbookonly"),
    verbatim("htmlonly", "endhtmlonly"),
    verbatim_end("endhtmlonly"),
    verbatim("latexonly", "endlatexonly"),
    verbatim_end("endlatexonly"),
    verbatim("xmlonly", "endxmlonly"),
    verbatim_end("endxmlonly"),
    verbatim("manonly", "endmanonly"),
    verbatim_end("endmanonly"),
    verbatim("rtfonly", "endrtfonly"),
    verbatim_end("endrtfonly"),
    verbatim("dot", "enddot"),
    verbatim_end("enddot"),
    verbatim("msc", "endmsc"),
    verbatim_end("endmsc"),
    verbatim("startuml", "enduml"),
    verbatim_end("enduml"),
    verbatim("internal", "endinternal"),
    verbatim_end("endinternal"),
    verbatim("parblock", "endparblock"),
    verbatim_end("endparblock"),
    verbatim("secreflist", "endsecreflist"),
    verbatim_end("endsecreflist"),
    // `\f$` is a `VerbatimBlockCommand` of one name, which ends its own block.
    verbatim("f$", "f$"),
    verbatim("f(", "f)"),
    verbatim_end("f)"),
    verbatim("f[", "f]"),
    verbatim_end("f]"),
    verbatim("f{", "f}"),
    verbatim_end("f}"),
    verbatim("textblock", "/textblock"),
    verbatim_end("/textblock"),
    verbatim("link", "/link"),
    verbatim_end("/link"),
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
    line("subpage"),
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
    // These are the `DeclarationVerbatimLineCommand` commands and the classes that derive from it.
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
];

/// Returns the command of `name`, as `CommandTraits::getCommandInfoOrNULL` does.
pub(super) fn info(name: &str) -> Option<&'static Info> {
    TABLE.iter().find(|info| info.name == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_name_is_once_in_the_table_and_each_verbatim_block_has_its_end_command() {
        for (index, info) in TABLE.iter().enumerate() {
            assert!(TABLE[..index].iter().all(|other| other.name != info.name), "{}", info.name);
            if let Class::VerbatimBlock { end } = info.class {
                let has_end = info.name == end
                    || super::info(end).is_some_and(|end_info| end_info.class == Class::VerbatimBlockEnd);
                assert!(has_end, "{}", info.name);
            }
        }
    }
}
