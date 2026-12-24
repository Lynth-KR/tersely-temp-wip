# `LuaCATS` annotation comments in Lua

This reader reads the doc comments of Lua that the annotations of `LuaLS` 3.19.4 define ([annotations]).
These annotations are the de facto standard of Lua in 2026, and LDoc is what older libraries write.
So the reader reads `LuaCATS` and not LDoc.
It ports the parser of the annotations of `LuaLS` 3.19.4.
It parses the text with comrak 1.4.0 as CommonMark with the tables, strikethrough, autolinks and task lists of GFM.
A project names the format with `lua = "luacats"` under `[doc-formats]`.
Without that entry, a doc comment of Lua is a plain comment.

## What the reader derives from the source

`LuaLS` is under the MIT license.
The reader ports the parser of the annotations from `script/parser/luadoc.lua` of `LuaLS` 3.19.4.

- It ports the tokens of `Parser`, the helpers from `parseTokens` to `slideToNextLine`, and the type grammar from `parseTable` to `parseType`.
- It ports the 26 cases of `docSwitch` and `convertTokens`.
- It ports the head and the tail of `buildLuaDoc`, and the marks that `trimTailComment` removes from a tail.

It does not port the binding of the annotations to the code, the trees of the parser and the hover.
It retains the source range of each part.

The wiki lists the Markdown of a description ([annotation formatting]), and `LuaLS` 3.19.4 has no parser of Markdown.
The reader parses the text with `comrak` 1.4.0, as cmark-gfm parses CommonMark with the tables, strikethrough, autolinks and task lists of GFM.
The parts of Markdown become what the [shared rules](../README.md#markdown) specify.

## Which comments are doc comments

- A line comment that starts with `---` is a doc line ([annotations]).
  The marker is the three dashes, and the dashes after them are text: `---- item` has the text `- item`.
- A line comment of four or more dashes and nothing else is a plain comment, the frame of a banner.
- A long comment whose text starts with `@` after blanks is a separate doc comment ([as], `buildLuaDoc` of `LuaLS` 3.19.4).
  Any other long comment is a plain comment.
  A long comment that no closing bracket closes is not a comment.
- A doc comment is a run of doc lines on consecutive lines.
  A blank line, a line of code and a plain comment end it.
  `split-doc-comment` reports a plain comment between two doc comments, which `bindDocs` of `LuaLS` 3.19.4 joins ([rule]).
  A long comment with an annotation is a doc comment too, so it is not a split.
- A doc line after code on its line is a doc comment of that one line, and the lines under it start another one.
  The reader reads it also where it documents no item.

## The text of a comment

The ported code determines the head and the name of an annotation, where each value ends, the tail and the value lines.

- The `---` of a doc line is `Dropped`.
  The wiki names no margin, so the Markdown counts an indent from the byte after the marker and removes no shared indent.
  So `---    code` contains an indented code block.
- The known names are the 25 annotations of the wiki and `public`, which the list lacks ([annotations list], [field]).
- A doc line with the head and a known name is an annotation line when the ported parser accepts its values.
  A doc line with the head and an unknown name, no name, or rejected values is a description line ([Places of prose](../README.md#places-of-prose)).
- A doc line with no head is a description line.
  The description lines between two annotation lines are one Markdown text.
  An annotation line, a value line or a line that an annotation spans ends that text.
- The text after the values on each line that an annotation spans is a tail.
  A tail is a Markdown text of its own, and each of its blocks becomes a paragraph.
  In a long comment, the tail runs to the closing bracket.

## What each part becomes

<!-- tersely-off[table]: each row pairs a part of the format with its kind and source. -->
| Part | Becomes | Scope | Source |
|---|---|---|---|
| The text of the description lines, in the blocks of Markdown | `Prose` | `Paragraph`, `Heading(level)`, `ListItem` or `BlockQuote` | [annotation formatting] |
| The `---` of a doc line, and the opener and the closing bracket of a long doc comment | `Dropped` | | [annotations], [as] |
| The head of an annotation line, with the blanks before `@`, the `@`, the blanks after it and the name, and the same of a tag of the project | `Dropped` | | [annotations list] |
| A doc line with the head that is not an annotation line: an unknown name, no name or rejected values | `Prose` | `Paragraph`, `Heading(level)`, `ListItem` or `BlockQuote` | [annotations list], [Places of prose](../README.md#places-of-prose) |
| The values of an annotation, on each line that it spans | `Dropped` | | [annotations list] |
| The value of `@source`, which is the whole rest of its line | `Dropped` | | [source], `docSwitch` of `LuaLS` 3.19.4 |
| The tail of `@param`, `@field`, `@alias` and `@return` | `Prose` | `Paragraph` | [param], [field], [alias], [return] |
| The tail of every other annotation | `Prose` | `Paragraph` | [Places of prose](../README.md#places-of-prose), [see] |
| The mark `@`, `#` or `--` before a tail | `Dropped` | | [return], [alias], `trimTailComment` of `LuaLS` 3.19.4 |
| A value line, up to the start of its tail | `Dropped` | | [alias] |
| The tail of a value line | `Prose` | `Paragraph` | [alias] |
| A Markdown code span | `Masked` | | [annotation formatting] |
| A fenced or indented code block, a table and a rule | No block | | [annotation formatting], [Tables](../README.md#tables) |
| `<br>` and a Markdown hard line break | `Break(Hard)` | | [annotation formatting] |
| An HTML tag with its attributes | `Dropped` | | [annotation formatting], [HTML](../README.md#html) |
| A character reference such as `&amp;`, decoded by the standard table of HTML | `Prose` | Inherited | [Character references](../README.md#character-references) |
| The text of a link | `Prose` | Inherited | [annotation formatting] |
| The alt text of an image | `Prose` | `AltText` | [annotation formatting] |
| The destination and the title of a link or an image, a link reference definition and the emphasis marks | `Dropped` | | [annotation formatting], [referring to symbols] |
| A bare URL | `Masked` | | [Masked](../README.md#masked) |

<!-- tersely-on -->

## Patches

- Each block that the shared Markdown produces for a tail is a `Paragraph`, and no list contains it (`blocks_of_parts` in `luacats.rs`).
  [The text of a comment](#the-text-of-a-comment) says so.

## Quirks

- A tail that is a Lua string is `Prose` with its quotation marks and its escapes, though `trimTailComment` of `LuaLS` 3.19.4 decodes such a tail.
- A `\n` at the end of a line is `Prose`, though [annotation formatting] lists it among the ways to end a line.
- No Lua comment of the corpus contains either.
- A tail starts where the parse ends, also after the generics of `@class` and the name of `@meta` ([class], [meta]).
  `buildLuaDoc` of `LuaLS` 3.19.4 starts it at the finish that the case returns, before them.

## Settings of a project

- `lua = "luacats"` under `[doc-formats]` enables the format for the files of Lua.
- `[doc-comments.luacats]` names the annotations that the project adds, such as the `note` of `---@note text`.
  - `prose-tags` names an annotation after which the rest of the line is prose.
  - `code-tags` names an annotation after which the rest of the line is code.
  - `ignore-tags` names an annotation after which the rest of the line is not prose.
- The name of an annotation has no `@`.
  The case of the name counts.
  The name starts with a letter, a digit or `_`, and it can also contain `.`, `*` and `-`.
  The 26 names that `LuaLS` reads, such as `param` or `public`, are errors of the configuration.
- [Tags of a project](../../../../docs/formats/index.md#tags-of-a-project) describes a name in two lists, and a label such as `Takes:`.
- Write code in a code span, in a fence, or in an indented block.

[alias]: https://luals.github.io/wiki/annotations/#alias
[annotation formatting]: https://luals.github.io/wiki/annotations/#annotation-formatting
[annotations]: https://luals.github.io/wiki/annotations/#annotations
[annotations list]: https://luals.github.io/wiki/annotations/#annotations-list
[class]: https://luals.github.io/wiki/annotations/#class
[as]: https://luals.github.io/wiki/annotations/#as
[field]: https://luals.github.io/wiki/annotations/#field
[meta]: https://luals.github.io/wiki/annotations/#meta
[param]: https://luals.github.io/wiki/annotations/#param
[referring to symbols]: https://luals.github.io/wiki/annotations/#referring-to-symbols
[return]: https://luals.github.io/wiki/annotations/#return
[rule]: ../../../../docs/rules/split-doc-comment.md
[see]: https://luals.github.io/wiki/annotations/#see
[source]: https://luals.github.io/wiki/annotations/#source
