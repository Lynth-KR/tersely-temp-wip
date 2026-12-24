# Comment-based help in PowerShell

This reader reads the comment-based help of PowerShell 7.7 in `.ps1` and `.psm1` files, and nothing else of a comment.
A `.psd1` file contains no help, and its comments are plain.
It reads the comments, the functions and the parameters with tree-sitter-powershell 0.26.6, and the boundaries with the functions of `HelpCommentsParser.cs` of PowerShell v7.7.1.
A project names the format with `powershell = "pshelp"` under `[doc-formats]`.
The page is [about_Comment_Based_Help] of PowerShell 7.7.

## What the reader derives from the source

PowerShell is under the MIT license.
Tersely ports these functions of [HelpCommentsParser.cs] of PowerShell v7.7.1 in `src/parse/extract/powershell/help_comments_parser.rs`: `CollectCommentText`, `GetSection`, `GetExampleSections`, `AnalyzeCommentBlock`, `IsCommentHelpText`, `GetCommentBlock`, `GetPrecedingCommentBlock`, `GetParameterComments` and `GetHelpCommentTokens`.
They determine where each help comment starts and ends for the extraction, and the reader maps each part with them.

## Which comments are doc comments

`GetCommentBlock` and `GetPrecedingCommentBlock` of [HelpCommentsParser.cs] determine which comments form a chunk.
`AnalyzeCommentBlock` determines whether a chunk is help, with the fifteen keywords of the page in any case.

A help chunk is in one of the places that the page names and `GetHelpCommentTokens` reads:

- Before the `function` keyword, with at most one blank line between.
- At the beginning of the body of a function.
- At the end of the body of a function.
- At the beginning of a script file, where only comments and blank lines precede it.
  When a function follows it, at least two blank lines are between them.
- At the end of a script file.

A `.psm1` file has the places of a function only, because `Get-Help` does not treat a module file as a script.
The page names `function` and scripts.
The parser also reads a `filter`, and the reader does too.
A function or script can have help in more than one of these places, and the reader reads each.

Every other comment is a plain comment, and the reader of plain comments reads it.
That includes a chunk in another place and a chunk that the parser rejects.
A blank line or a token of code ends a chunk, and the reader reads the chunks on both sides separately.

## The text of a comment

The text is what `CollectCommentText` returns.
A byte that it removes is in no run of a block:

- The markers `<#` and `#>` of a block comment.
- All the `#` at the start of a line comment.
- The blanks at the start and at the end of a line of a section.

The lines of one paragraph join with `Break(Soft)`.
A blank line ends a paragraph.
A star, a dash, a backtick or a `<` in a section is `Prose`.

## What each part becomes

The content of a keyword is the lines after its keyword line, to the next keyword line or the end of the chunk.

<!-- tersely-off[table]: each row pairs a part of the format with its kind and source. -->
| Part | Becomes | Scope | Source |
|---|---|---|---|
| A keyword line: the keyword and the blanks after it | `Dropped` | | [about_Comment_Based_Help] |
| The value on the line of a keyword that has one | `Dropped` | | [about_Comment_Based_Help] |
| The content of `.SYNOPSIS`, `.DESCRIPTION` and `.NOTES` | `Prose` | `Paragraph` | [about_Comment_Based_Help], sections `.SYNOPSIS`, `.DESCRIPTION` and `.NOTES` |
| The content of `.PARAMETER` | `Prose` | `Paragraph` | [about_Comment_Based_Help], section `.PARAMETER` |
| The name on the line of `.PARAMETER` | `Dropped` | | [about_Comment_Based_Help], section `.PARAMETER` |
| The value of `.FORWARDHELPTARGETNAME`, `.FORWARDHELPCATEGORY`, `.REMOTEHELPRUNSPACE` and `.EXTERNALHELP` | `Dropped` | | [about_Comment_Based_Help], the sections of these keywords |
| The content of `.LINK`, `.COMPONENT`, `.ROLE` and `.FUNCTIONALITY` | No block | | [about_Comment_Based_Help], the sections of these keywords |
| The content of `.INPUTS` and `.OUTPUTS` | No block | | [about_Comment_Based_Help], sections `.INPUTS` and `.OUTPUTS` |
| The content of `.EXAMPLE` before the split of `GetExampleSections` | No block | | [about_Comment_Based_Help], section `.EXAMPLE` |
| The content of `.EXAMPLE` after the split | `Prose` | `Paragraph` | [about_Comment_Based_Help], section `.EXAMPLE` |
| A comment directly before a parameter, in a function or script that has a help chunk | `Prose` | `Paragraph` | [about_Comment_Based_Help], section `.PARAMETER` |

<!-- tersely-on -->

The comment before a parameter ends at the first keyword line.
A comment after code on its line, such as the one after `$A,`, is not a comment before the next parameter.
A chunk with `.EXTERNALHELP` is help, and the reader maps its other keywords by the same table.

## Patches

- The reader uses no shared layer of Markdown or HTML, and it builds the blocks of a help comment itself (`pshelp.rs`).

## Quirks

- A parameter comment is the comment directly before the parameter, as the page says.
  `GetParameterComments` also reads comments inside and after the parameter, and allows one blank line before it.
- A `configuration` keyword is not supported: the grammar has none, and the comment before it is plain.
- A lone `\r` is not a line end, so `CollectCommentText` does not split a line there.
- tree-sitter-powershell 0.26.6 reads a backtick before `#>` in a block comment as an escape, and the tokenizer of PowerShell does not.
  The extraction parses a copy where that backtick is a blank.
- In an expandable string, tree-sitter-powershell 0.26.6 can read a `#` after a variable or a subexpression as a comment.
  An example is the `#` in `"Item $name # 1"`.
  The extraction drops a comment node that does not start with `#` or `<#`, and one whose parent is such a string.
  If the node also contains the closing quotation mark, the grammar finds no end of the string.
  The reader can then miss the comments after the string, and it can read the text of a later here-string as a comment.

## Settings of a project

- `powershell = "pshelp"` under `[doc-formats]` enables the format for `.ps1` and `.psm1` files.
- `[doc-comments.pshelp]` accepts `prose-tags` and `ignore-tags`.
  [Tags of a project](../../../../docs/formats/index.md#tags-of-a-project) states what a name and a label match.
- Comment-based help has no mark for code in a sentence, so a backtick is text.
  The code of an example belongs under `.EXAMPLE`.

[about_Comment_Based_Help]: https://learn.microsoft.com/powershell/module/microsoft.powershell.core/about/about_comment_based_help?view=powershell-7.7
[HelpCommentsParser.cs]: https://github.com/PowerShell/PowerShell/blob/v7.7.1/src/System.Management.Automation/help/HelpCommentsParser.cs
