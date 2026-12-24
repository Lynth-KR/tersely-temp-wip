# Doc comments in Go

This reader reads the doc comments of Go, and nothing else of a comment.
It reads them with a port of go/doc/comment of Go 1.27.4, without `Italic` and without the replacement of quotation marks.
A project names the format with `go = "godoc"` under `[doc-formats]`.

## What the reader derives from the source

It ports `CommentGroup.Text` of [go/ast] and the parser of [go/doc/comment], both of Go 1.27.4.
The port applies four settings:

- The parser produces no `Italic`.
- Every `[Name]` and `[Recv.Name]` counts as declared.
- A package name resolves as `go/doc` of Go 1.27.4 resolves it: `readFile`, `readPackage` and `assumedPackageName` of [reader.go], `Package.lookupPackage` of [doc.go] and `lookupPkg` of [parse.go].
- The replacement of quotation marks is off.

The page is [Go Doc Comments].

## Which comments are doc comments

Go has no doc marker, so the position of the comment determines whether it is a doc comment.
The page defines doc comments as the comments "immediately before top-level package, const, func, type, and var declarations with no intervening newlines" ([Go Doc Comments]).
`consumeCommentGroup` and `next` of [go/parser/parser.go] in Go 1.27.4 determine which comments form a group and which group is the doc comment of a declaration.
The declarations are:

- The package clause ([Packages]).
- A function or a method ([Funcs]).
- A top-level `const`, `var` or `type` declaration ([Types], [Consts], [Vars]).

Every other comment is a plain comment, and the reader of plain comments reads it.
It covers a comment after code, a comment inside a function body, and a comment that a blank line separates from its declaration.
It covers a comment before a field, an interface method, a `const` or `var` spec, or `import`.
It covers a comment before a type spec inside a parenthesized `type` group too.
A comment group that contains comments of both markers is one doc comment.

The reader does not read a generated file.
That is a file with a line `// Code generated … DO NOT EDIT.` in a comment before its package clause, as `generator` of [go/ast/ast.go] reads it ([go help generate]).

The comments of the preamble of `import "C"` are C code for the C compiler, as the [cgo guide] says.
Extraction drops them whole, so no reader receives them.
The preamble is the doc comment of the spec `import "C"`.
When the spec has none and is the only spec, it is the doc comment of the declaration.

## The text of a comment

The text is what `CommentGroup.Text` returns ([go/ast/ast.go], [Syntax]), and `unindent` of [go/doc/comment/parse.go] then removes the common indent.
A byte that they remove is in no run of a block:

- The marker `//` and the one space after it, and the markers `/*` and `*/`.
- A directive line ([Directives]), as `isDirective` of [go/ast/ast.go] reads it.
  A group of directives alone is a doc comment with no prose.
- What else `CommentGroup.Text` and `unindent` remove: the blanks and the blank lines that they drop, and the indent that all lines share.

The scanner of Go drops each carriage return ([go/scanner/scanner.go], `stripCR`), so a CRLF file produces the text of an LF file.
A byte order mark at the start of the file is not code (the same file).

The lines of one block join with `Break(Soft)`.
A star at the start of a line is text, so the doc comment has no decoration.
The comment layer reads a directive of Tersely, a line that opens with `tersely-` and its kind.
`//tersely-off` and `// tersely-off` both reach the comment layer, and `//tersely:off` matches the directive form of Go and is `Dropped`.

## What the reader ignores

- The expected output of an `Example` function is in a function body, so it is not a doc comment.
  The reader of plain comments treats it as data of a test.
- The rendering steps of the Go tools: the links to `pkg.go.dev`, the wrap of lines and the printers ([Rendering](../README.md#rendering)).
- The checks of the form of a doc comment, such as the opening sentence `Package x ...`, which belong to a linter of Go.

## Forms that the reader leaves as they are

- The marker of another kind of list inside a list item, such as `2.` in a bullet item, is text of the item.
  Go doc has no such form, so the rules of sentences can end a sentence at the marker.
  The author is expected to rewrite the list.
- A comment that opens with the form of a note of go/doc is a note.
  This applies also when the form is an abbreviation or code, such as `CRC(crc, O) in the description`.
  The marker is `Dropped`.
  The text after it is prose.

## What each part becomes

<!-- tersely-off[table]: each row pairs a part of the format with its kind and source. -->
| Part | Becomes | Scope | Source |
|---|---|---|---|
| The text of a `Paragraph` | `Prose` | `Paragraph` | [Paragraphs] |
| The text of a `Heading`, with `#` or implicit | `Prose` | `Heading(1)` | [Headings] |
| The `#` of a heading and the blanks after it | `Dropped` | | [Headings] |
| The text of each paragraph of a `List` item, with a marker of the other kind that the parser keeps in it | `Prose` | `ListItem` | [Lists] |
| The marker of a list item and the blanks after it | `Dropped` | | [Lists] |
| A `Code` block | No block | | [Code blocks] |
| A directive line | `Dropped` | | [Directives] |
| A link definition `[Text]: URL`, its whole line | No block | | [Links] |
| The brackets of a `Link` that has a definition | `Dropped` | | [Links] |
| The text of a `Link` that has a definition | `Prose` | Inherited | [Links] |
| A bare URL in the text of a `Link` that has a definition | `Masked` | | [Links], the GFM rule of [Masked](../README.md#masked) |
| The brackets of a `DocLink` | `Dropped` | | [Doc links] |
| The text of a `DocLink`, with its leading `*` | `Masked` | | [Doc links], `stdPkgs` of [go/doc/comment/std.go] for the standard names such as `[os]` |
| An automatic `Link` to a bare URL, to the end that `autoURL` returns | `Masked` | | [Links], `autoURL` of [go/doc/comment/parse.go], [Masked](../README.md#masked) |
| Other text in brackets, with its brackets | `Prose` | Inherited | [Links] |
| Text in a `Heading`, brackets included | `Prose` | `Heading(1)` | [Headings] |
| A bare URL in a `Heading` | `Masked` | | [Headings], the GFM rule of [Masked](../README.md#masked) |
| A backtick, a doubled backtick, a doubled single quote, a star, an underscore, an HTML tag, an entity and a backslash | `Prose` | Inherited | [Syntax] |
| The name that opens a doc comment, when its first block is not a code block and the declaration after the comment declares the name, after an optional `A`, `An` or `The` | `Masked` | | [Types] |
| The marker `MARKER(uid):` of a note at the start of a comment, with the optional colon, and the blanks after it | `Dropped` | | [Notes], `noteCommentRx` of [go/doc/reader.go] |
| The body of a note | `Prose` | Inherited | [Notes] |
| A `Deprecated:` paragraph | `Prose` | `Paragraph` | [Deprecations] |

<!-- tersely-on -->

A link uses the text since the innermost `[` as its key ([Links]).
A path with a `/` is a doc link when it is a valid import path: `lookupPkg` of `parse.go` in Go 1.27.4 ([Doc links]).
`[Name]` and `[Recv.Name]` are `Masked` even when the package does not declare the name.
`[json.Decoder]` is a `DocLink` and `Masked` when the file imports `encoding/json`.
Consider a name `[pkg.Name]` that no import of the file provides.
If the standard names and the import paths do not accept it either, it is `Prose` with its brackets.

## Patches

The reader parses no comment with the shared layer of Markdown or of HTML.
It reads each comment with its port of go/doc/comment ([What the reader derives from the source](#what-the-reader-derives-from-the-source)).

## Quirks

- `[os/sys.File]` is a doc link and `Masked`, as the parser of Go 1.27.4 reads it.
  Yet go.dev/doc/comment says that a path with no domain and no standard package name is not a doc link.
- `BUG(): text`, with an empty uid, is a label of the comment layer, whose labels accept empty parentheses.
  go/doc needs a uid of one character or more.

Where the page and the parser of Go 1.27.4 differ, the reader follows the page in two places:

- `[Link]` is the link in `[Text [Link]`.
- A comment before a type spec in a parenthesized `type` group is a plain comment.

## Settings of a project

- `go = "godoc"` under `[doc-formats]` enables the format for the files of Go.
- `[doc-comments.godoc]` accepts `prose-tags` and `ignore-tags`.
  [Tags of a project](../../../../docs/formats/index.md#tags-of-a-project) states what a name and a label match.
- Write code in an indented block, or a name of code in brackets, such as `[http.Client]`.
  Go doc has no code span.
- Tersely reads no generated Go file, which contains the line `// Code generated ... DO NOT EDIT.` before its package clause.
- A plain comment of a Go file opens a paragraph at the marker of a note too, such as `TODO(uid):`.

[go/ast/ast.go]: https://github.com/golang/go/blob/go1.27.4/src/go/ast/ast.go
[go help generate]: https://pkg.go.dev/cmd/go#hdr-Generate_Go_files_by_processing_source
[go/ast]: https://github.com/golang/go/blob/go1.27.4/src/go/ast/ast.go
[go/doc/comment]: https://github.com/golang/go/blob/go1.27.4/src/go/doc/comment/parse.go
[reader.go]: https://github.com/golang/go/blob/go1.27.4/src/go/doc/reader.go
[doc.go]: https://github.com/golang/go/blob/go1.27.4/src/go/doc/doc.go
[parse.go]: https://github.com/golang/go/blob/go1.27.4/src/go/doc/comment/parse.go
[Go Doc Comments]: https://go.dev/doc/comment
[go/parser/parser.go]: https://github.com/golang/go/blob/go1.27.4/src/go/parser/parser.go
[Packages]: https://go.dev/doc/comment#package
[Funcs]: https://go.dev/doc/comment#func
[Types]: https://go.dev/doc/comment#type
[Consts]: https://go.dev/doc/comment#const
[Vars]: https://go.dev/doc/comment#var
[cgo guide]: https://pkg.go.dev/cmd/cgo
[Syntax]: https://go.dev/doc/comment#syntax
[go/doc/comment/parse.go]: https://github.com/golang/go/blob/go1.27.4/src/go/doc/comment/parse.go
[Directives]: https://go.dev/doc/comment#directives
[go/scanner/scanner.go]: https://github.com/golang/go/blob/go1.27.4/src/go/scanner/scanner.go
[Paragraphs]: https://go.dev/doc/comment#paragraphs
[Headings]: https://go.dev/doc/comment#headings
[Lists]: https://go.dev/doc/comment#lists
[Code blocks]: https://go.dev/doc/comment#code
[Links]: https://go.dev/doc/comment#links
[Doc links]: https://go.dev/doc/comment#doclinks
[go/doc/comment/std.go]: https://github.com/golang/go/blob/go1.27.4/src/go/doc/comment/std.go
[Notes]: https://go.dev/doc/comment#notes
[go/doc/reader.go]: https://github.com/golang/go/blob/go1.27.4/src/go/doc/reader.go
[Deprecations]: https://go.dev/doc/comment#deprecations
