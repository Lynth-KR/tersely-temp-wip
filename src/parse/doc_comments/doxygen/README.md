# Doxygen comments in C and C++

This reader reads the commands of the comment parser of Clang (LLVM 23.1.7), with `\{` and `\}`.
It parses the text around them with `comrak` 1.4.0 as CommonMark with the extensions of GFM, and its parts become what the [shared rules](../README.md#markdown) specify.
The reader decodes a character reference in raw HTML there.
The forms that only Doxygen reads are legacy, and their authors are expected to rewrite them ([Legacy](#legacy)).
The syntax of Doxygen that is not Markdown is an anti-pattern in 2026.
Doxygen is under the GPL 2.0, so its parser cannot ship beside the MIT license of Tersely.
So the reader reads Doxygen only in the comments that their authors write in Markdown.
A project names the format with `c = "doxygen"` or `cpp = "doxygen"` under `[doc-formats]`, and the table of its commands is `[doc-comments.doxygen]`.

## What the reader derives from the source

LLVM is under the Apache License v2.0 with LLVM Exceptions.
The reader ports `CommentCommands.td`, `CommentLexer.cpp`, `CommentParser.cpp` and `RawCommentList.cpp` of LLVM 23.1.7.

## Which comments are doc comments

- `/**`, `/*!` and a run of `///` or `//!` lines are doc comments ([docblocks]).
  A `<` after the marker documents the member before the comment ([memberdoc]).
- `////`, `/***` and `/**/` are plain comments.
  Clang treats them as doc comments.
- Comments that the source writes separately remain separate, as for every format.
  So a block comment and a line comment on adjacent lines are two comments, which Clang merges.

## The text of a comment

The text is that of `RawComment::getFormattedLines` of LLVM 23.1.7, with one change ([Quirks](#quirks)).

## Commands

- A name in `CommentCommands.td` of LLVM 23.1.7 is a command, and its kind there determines where its arguments end.
  Any other name is text.
- `\{` and `\}` are commands too ([memgroup]).
- A command in a code span or a code block is code.
  In an HTML block, GFM reads no code span, but Doxygen 1.18.0 does.
  So the text between backticks on one line is code there too (`mask_code_spans` in `doxygen.rs`).
- A command in a table is part of the table, which produces no block.
  The body of a verbatim block command in a `<table>` is also part of the table, even when the body contains a blank line.
  If such a command has no end command, it opens no block there, so the text after the table remains prose.
  If a line after the header starts with a block command, a verbatim line command or a verbatim block command, that line ends the table.
  A command of `prose-tags` or `ignore-tags` ends the table there too.
  `\subpage`, `\link`, `\f$` and `\f(` end no table, because Doxygen reads a link or a formula inside a sentence.
  `\if`, `\ifnot`, `\else`, `\elseif`, `\endif`, `\cond` and `\endcond` end no table, because the lines that they select can be rows.

## HTML

HTML follows CommonMark ([raw HTML]).
HTML in a comment is legacy, because Markdown can express the same content.

## Legacy

The reader parses these forms as CommonMark parses text:

- The commands that only Doxygen has, such as `\important`, `\mermaid` and `\snippetdoc`.
- The Markdown that only Doxygen has, such as `-#` lists, `[TOC]` and heading ids.
- The autolinks of Doxygen.

`markdown-dialect` reports a `-#` list and `[TOC]` in a comment of C or C++.
The other forms need more than a pattern to find, or have the same shape as text.

## What each part becomes

<!-- tersely-off[table]: each row pairs a part of the format with its kind and source. -->
| Part | Becomes | Scope | Source |
|---|---|---|---|
| The paragraph of `\brief`, `\short`, `\details`, `\returns`, `\return`, `\result`, `\deprecated`, `\attention`, `\bug`, `\copyright`, `\invariant`, `\note`, `\post`, `\pre`, `\remark`, `\remarks`, `\since`, `\test`, `\todo`, `\warning`, `\abstract` and `\discussion` | `Prose` | `Paragraph` | [commands] |
| The paragraph of `\param`, `\tparam`, `\templatefield`, `\throws`, `\throw`, `\exception` and `\retval`, after the arguments | `Prose` | `Paragraph` | [param] |
| The arguments of those commands | `Dropped` | | [param] |
| The paragraph of `\li` and `\arg` | `Prose` | `ListItem` | [li] |
| The heading of `\par` | `Prose` | `Heading(4)` | [commands] |
| The paragraph of `\par` | `Prose` | `Paragraph` | [commands] |
| The paragraph of `\classdesign`, `\dependency`, `\helper`, `\helps`, `\instancesize`, `\ownership`, `\performance` and `\security` | `Prose` | `Paragraph` | `CommentCommands.td` of LLVM 23.1.7 |
| The paragraph of `\author`, `\authors`, `\date`, `\version`, `\headerfile`, `\coclass`, `\helperclass` and `\superclass` | No block | | [commands] |
| The paragraph of `\see`, `\sa` and `\seealso` | No block | | [sa] |
| The arguments of `\xrefitem` | `Dropped` | | [commands] |
| The paragraph of `\xrefitem` | `Prose` | `Paragraph` | [commands] |
| The argument of `\c`, `\p`, `\ref`, `\refitem` and `\cite` | `Masked` | | [commands] |
| The argument of `\a`, `\b`, `\e` and `\em` | `Prose` | Inherited | [commands] |
| The argument of `\anchor`, `\copybrief`, `\copydetails`, `\copydoc`, `\emoji`, `\extends`, `\implements`, `\memberof`, `\relates`, `\related`, `\relatesalso` and `\relatedalso` | `Dropped` | | [commands] |
| The title of `\mainpage` | `Prose` | `Heading(1)` | [commands] |
| The title of `\name` | `Prose` | `Heading(2)` | [commands] |
| The title of `\page`, `\section`, `\defgroup`, `\addtogroup` and `\weakgroup` | `Prose` | `Heading(1)` | [section] |
| The title of `\subsection` | `Prose` | `Heading(2)` | [commands] |
| The title of `\subsubsection` | `Prose` | `Heading(3)` | [commands] |
| The title of `\paragraph` | `Prose` | `Heading(4)` | [commands] |
| The text of `\subpage` | `Prose` | Inherited | [subpage] |
| The name before the title or the text of those commands | `Dropped` | | [commands] |
| The quoted caption of `\image`, `\dotfile`, `\mscfile` and `\diafile` | `Prose` | `AltText` | [commands] |
| The quotes around that caption | `Dropped` | | [commands] |
| The argument of every other verbatim line command | No block | | `CommentCommands.td` of LLVM 23.1.7 |
| A link from `\link` to its end command, and a formula from `\f$` to `\f$` or from `\f(` to `\f)`, in a sentence | `Masked` | Inherited | [Quirks](#quirks) |
| The body of every other verbatim block command | No block | | `CommentCommands.td` of LLVM 23.1.7 |
| The name of every other command, with its marker | `Dropped` | | |

<!-- tersely-on -->

The shared Markdown parses each stretch of text outside the bodies of verbatim blocks separately, so the levels of each stretch count from zero.
If a stretch contains more than 100 levels, the comment produces no block, as the [shared rules](../README.md#nesting) specify.
A level in the body of a verbatim block does not count.

## Patches

- The reader excludes the body of each verbatim block command, such as `\code`, from the Markdown.
  It finds the command in the blocks that the shared Markdown produces from the text after the previous body.
  The shared Markdown then parses each stretch outside the bodies separately (`segments.rs`).
- A link or a formula in a sentence ends no stretch.
  The reader writes one character in place of the text on each of its lines, so the Markdown reads no markup there.
  In the block, the text then replaces that character as code (`BlockWriter::cells_with_inline_code` in `block_writer.rs`).
- If a stretch contains cells of a `<table>` but not its start tag, the shared Markdown reads those cells as prose.
  So no new stretch starts after a verbatim block in such a table, or in other HTML that is not prose.
  The reader also replaces the text on each line of such a block with one character (`StretchEdit` in `segments.rs`).
  If the HTML ends on the line of the begin command, as in a heading, the reader does not find the block.
  The body of such a block is prose.
- GFM ends a table at a blank line or at the start of another block.
  GFM recognizes no command.
  So the reader writes a blank line before a line whose command ends a table (`markdown_stretch` and `ends_table` in `segments.rs`).
- The reader reads the commands in the characters of each block that the shared Markdown produces (`block_writer.rs` and `parser.rs`).
  The table above states what each command and its arguments become.

## Quirks

- [Which comments are doc comments](#which-comments-are-doc-comments) names two readings that differ from Clang: the markers of a banner, and comments on adjacent lines.
- `\{` and `\}` are commands, which the table of Clang lacks ([memgroup]).
- `\endlink` and `@endlink` end `\link`, as in Doxygen 1.18.0.
  Clang ends `\link` only at `\/link`, so there `\endlink` does not end the block.
- A link and the formulas `\f$` and `\f(` are parts of their sentence, as in Doxygen 1.18.0.
  In Clang, each of them is a verbatim block, which ends the paragraph.
  If the link or the formula contains a blank line, the reader reads it as Clang does.
- The reader corrects no misspelled name of a command.
  Clang corrects such a name for its warnings.
- The indent column is the column of the first text, also when the line of the opener contains none.
  `RawComment::getFormattedLines` of LLVM 23.1.7 counts from column 0 there.

## Settings of a project

- `c = "doxygen"` and `cpp = "doxygen"` under `[doc-formats]` enable the format for the files of C and C++.
- `[doc-comments.doxygen]` names the commands that the project adds, as the `ALIASES` of a `Doxyfile` do.
  The reader does not read the `Doxyfile`.
  - `prose-tags` names a command whose paragraph is prose, as the paragraph after `@note` is.
  - `code-tags` names a command that is a word of code in a sentence, such as `@true`.
  - `ignore-tags` names a command whose line is not prose, such as `@library{wxcore}`.
- The name of a command contains ASCII letters, digits and `_`, and its case counts.
  A `@` or a `\` before it is optional.
  The text in braces right after the command, such as `{wxcore}`, belongs to the command.
  A command that Clang reads, such as `overload`, is an error of the configuration.
- [Tags of a project](../../../../docs/formats/index.md#tags-of-a-project) describes a name in two lists, and a label such as `Takes:`.
- Write code in a code span, in a fence, or between `@code` and `@endcode`.
  - The word of `\c` extends to the next blank, so the word of `\c size.` includes the stop.
    At the end of a sentence, write `` `size`. ``.
  - The `<T>` of `vector<T>` is an HTML tag, so write the type in a code span.
- No rule reads the paragraph of `@see`, `@author`, `@date` and `@version`, or the text between `@internal` and `@endinternal`.

[docblocks]: https://www.doxygen.nl/manual/docblocks.html#specialblock
[memberdoc]: https://www.doxygen.nl/manual/docblocks.html#memberdoc
[memgroup]: https://www.doxygen.nl/manual/grouping.html#memgroup
[commands]: https://www.doxygen.nl/manual/commands.html
[param]: https://www.doxygen.nl/manual/commands.html#cmdparam
[li]: https://www.doxygen.nl/manual/commands.html#cmdli
[sa]: https://www.doxygen.nl/manual/commands.html#cmdsa
[section]: https://www.doxygen.nl/manual/commands.html#cmdsection
[subpage]: https://www.doxygen.nl/manual/commands.html#cmdsubpage
[raw HTML]: https://spec.commonmark.org/0.31.2/#raw-html
