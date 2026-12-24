# Doc comments in Zig

This reader reads the doc comments of Zig, and nothing else of a comment.
Autodoc, the doc tool that ships with the compiler, reads their text as a subset of Markdown.
The module comment of the parser of Autodoc documents that subset ([markdown.zig]).
The reader parses it with a port of the Markdown parser of Autodoc in Zig 0.17.1.
A project names the format with `zig = "zigdoc"` under `[doc-formats]`.

## What the reader derives from the source

Zig is under the MIT license, and the reader ports the Markdown parser of Autodoc in Zig 0.17.1.

- It ports nothing of the tokenizer ([tokenizer.zig]).
- From Autodoc it ports the loop of `render_docs` that feeds the doc tokens to the parser ([main.zig]).
- From the Markdown parser of Autodoc ([Parser.zig]) it ports the parsing:
  - It ports the blocks with `Block.canAccept`, `Block.match`, `feedLine`, `endInput`, `appendBlockStart`, `startBlock`, `startListItem`, `startTableRow`, `parseTableHeaderDelimiter`, `parseTableHeaderDelimiterCell`, `startHeading`, `startCodeBlock`, `startBlockquote`, `isThematicBreak` and `closeLastBlock`.
  - It ports the inlines with `parseInlines`, `InlineParser.parse`, `parseLink`, `parseAutolink`, `parseTextAutolink`, `isPreTextAutolink`, `isPostTextAutolink`, `parseEmphasis`, `parseCodeSpan`, `encodeChildren`, `encodeTextNode` and `TextIterator`.
  - It ports the tests of characters, `isBlank` and `isPunctuation`.

## Which comments are doc comments

- A `doc_comment` token, `///`, documents the item below it.
  A `container_doc_comment` token, `//!`, documents the container that contains it ([Doc Comments], [Top-Level Doc Comments]).
  A comment whose opener is exactly `///` is a `doc_comment` token.
  One whose opener is exactly `//!` is a `container_doc_comment` token.
  A `////` comment is not a doc comment ([Doc Comments]).
- Each comment with such an opener is a doc comment, wherever it occurs ([Places of prose](../README.md#places-of-prose)).
- A run of `///` tokens with no other token between them is one text for Autodoc, and so is a run of `//!` tokens.
  Blank lines and plain comments between them are not tokens, so they do not end the run and are not part of the text.
  The reader does not join them: each run of lines that nothing separates is a separate text.
  A blank line or a plain comment between two doc comments of one run splits them, and the split is a finding of `split-doc-comment`.
  The finding is located at the first blank line or plain comment after the first doc comment.
- A byte order mark at the start of the file is not part of a comment.
- A `//!` run and the `///` run right after it are two texts.
  The reference assigns them to two items ([Doc Comments], [Top-Level Doc Comments]).
- The `//!` text of a nested container is prose too ([Top-Level Doc Comments]).
- A line that opens with `///!` is a doc comment of `///`, so the `!` is the first character of its text and is `Prose`.

## The text of a comment

The marker, the three bytes `///` or `//!`, is `Dropped`, and so are the blanks before it.
The text of a line is the rest of the token.
The blanks that the parser drops from a line are `Dropped`.

## Malformed comments

A comment that contains a byte that the grammar forbids is an invalid token of the tokenizer ([Grammar]).
A doc comment that contains such a byte produces no block.
The reader reports `malformed-doc-comment` at that byte.
The compiler rejects every other invalid token too, and the reader does not follow the tokenizer there.
This also applies to a file that is not valid UTF-8.

## What each part becomes

A part that the ported parser does not read is text, and it is `Prose` as written.
Strikethrough, footnotes, task lists, HTML, link reference definitions and character references are such parts.

<!-- tersely-off[table]: each row pairs a part of the format with its kind and source. -->
| Part | Becomes | Scope | Source |
|---|---|---|---|
| A paragraph | `Prose` | `Paragraph` | [Paragraph] |
| The text of a heading | `Prose` | `Heading(level)` | [Heading] |
| The text of a list item | `Prose` | `ListItem` | [List item][List item: L9-L22] |
| The paragraphs of a quote | `Prose` | `BlockQuote` | [Blockquote] |
| The text of a link | `Prose` | Inherited | [Link] |
| The alt text of an image | `Prose` | `AltText` | [Image] |
| The text between emphasis marks | `Prose` | Inherited | [Emphasis] |
| The mark after the `\` of an escape | `Prose` | Inherited | [Text][Text: L119-L125] |
| The text of a code span | `Masked` | | [Code span] |
| A bare URL in the text of a link or an image | `Masked` | | [Masked](../README.md#masked), `isPreTextAutolink` of [Parser.zig] |
| The target of an autolink, between angle brackets or bare | `Masked` | | [Autolink] |
| A line end of a block | `Break(Soft)` | | [Text][Text: L119-L122] |
| A hard line break, which is a `\` at the end of a line of a paragraph | `Break(Hard)` | | [Text][Text: L119-L122] |
| The marks of a block: the `#` of a heading, the marker of a list item, the `>` of a quote and a rule | `Dropped` | | [Heading], [List item][List item: L9-L14], [Blockquote], [Thematic break] |
| The marks of an inline: the `\` of an escape and of a hard line break, the marks of emphasis, the backticks of a code span, the `!`, brackets, parentheses and target of a link or an image, and the angle brackets of an autolink | `Dropped` | | [Inlines] |
| A code block | No block | | [Code block] |

<!-- tersely-on -->

A paragraph in a list item or a block quote receives the scope of the outermost one.
A heading retains its own scope.

A code span is `Masked` also where Autodoc links it to a declaration (`render_docs`, [Rendering](../README.md#rendering)).

A comment of more than 100 levels produces no block, as the [shared rules](../README.md#nesting) specify.

## Patches

The reader parses no comment with the shared layer of Markdown or of HTML.
`parser.rs` ports the parser of Autodoc, and the table above states what each part becomes.

## Quirks

None.

## Settings of a project

- `zig = "zigdoc"` under `[doc-formats]` enables the format for the files of Zig.
- `[doc-comments.zigdoc]` accepts `prose-tags` and `ignore-tags`.
  [Tags of a project](../../../../docs/formats/index.md#tags-of-a-project) states what a name and a label match.
  The reference and Autodoc define no tag and no command in a doc comment, so no name is an error of the configuration.
- A default label of the comment layer, such as `TODO:` or `NOTE(name):`, at the start of a line is `Dropped`.
  The text after it is a separate text.
- Write code in a code span or in a fence.

[markdown.zig]: https://codeberg.org/ziglang/zig/src/tag/0.17.1/lib/docs/wasm/markdown.zig#L1-L125
[tokenizer.zig]: https://codeberg.org/ziglang/zig/src/tag/0.17.1/lib/std/zig/tokenizer.zig
[main.zig]: https://codeberg.org/ziglang/zig/src/tag/0.17.1/lib/docs/wasm/main.zig#L682-L700
[Parser.zig]: https://codeberg.org/ziglang/zig/src/tag/0.17.1/lib/docs/wasm/markdown/Parser.zig
[Doc Comments]: https://ziglang.org/documentation/0.17.1/#Doc-Comments
[Top-Level Doc Comments]: https://ziglang.org/documentation/0.17.1/#Top-Level-Doc-Comments
[Paragraph]: https://codeberg.org/ziglang/zig/src/tag/0.17.1/lib/docs/wasm/markdown.zig#L49-L61
[Heading]: https://codeberg.org/ziglang/zig/src/tag/0.17.1/lib/docs/wasm/markdown.zig#L35-L36
[List item: L9-L22]: https://codeberg.org/ziglang/zig/src/tag/0.17.1/lib/docs/wasm/markdown.zig#L9-L22
[Blockquote]: https://codeberg.org/ziglang/zig/src/tag/0.17.1/lib/docs/wasm/markdown.zig#L47
[Link]: https://codeberg.org/ziglang/zig/src/tag/0.17.1/lib/docs/wasm/markdown.zig#L74-L77
[Image]: https://codeberg.org/ziglang/zig/src/tag/0.17.1/lib/docs/wasm/markdown.zig#L89-L91
[Emphasis]: https://codeberg.org/ziglang/zig/src/tag/0.17.1/lib/docs/wasm/markdown.zig#L92-L114
[Text: L119-L125]: https://codeberg.org/ziglang/zig/src/tag/0.17.1/lib/docs/wasm/markdown.zig#L119-L125
[Code span]: https://codeberg.org/ziglang/zig/src/tag/0.17.1/lib/docs/wasm/markdown.zig#L115-L118
[Autolink]: https://codeberg.org/ziglang/zig/src/tag/0.17.1/lib/docs/wasm/markdown.zig#L78-L87
[Text: L119-L122]: https://codeberg.org/ziglang/zig/src/tag/0.17.1/lib/docs/wasm/markdown.zig#L119-L122
[List item: L9-L14]: https://codeberg.org/ziglang/zig/src/tag/0.17.1/lib/docs/wasm/markdown.zig#L9-L14
[Thematic break]: https://codeberg.org/ziglang/zig/src/tag/0.17.1/lib/docs/wasm/markdown.zig#L63-L64
[Inlines]: https://codeberg.org/ziglang/zig/src/tag/0.17.1/lib/docs/wasm/markdown.zig#L72-L125
[Code block]: https://codeberg.org/ziglang/zig/src/tag/0.17.1/lib/docs/wasm/markdown.zig#L38-L45
[Grammar]: https://ziglang.org/documentation/0.17.1/#Grammar
