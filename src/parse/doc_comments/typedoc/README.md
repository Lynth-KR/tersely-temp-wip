# TypeDoc comments in TypeScript

This reader reads the doc comments of TypeScript as the manual of TypeDoc 0.28.20 and the spec of TSDoc describe them.
It reads the summary and the prose of each tag, and retains the default kinds of TypeDoc tags.
The grammar is that of TypeDoc and not that of TSDoc alone, so the reader reads a comment written for either.
It reads the tags with a scanner of its own, the HTML with html5gum 0.9.2, and the Markdown with comrak 1.4.0.
A project names the format with `typescript = "typedoc"` under `[doc-formats]`, and with `typescriptreact = "typedoc"` for `.tsx` files.

## What the reader derives from the source

TypeDoc is under the Apache-2.0 license.
Where the manual is silent, the reader derives each rule from these files of TypeDoc 0.28.20, in `src/lib/converter/comments/` unless the item names another folder:

- The openers in `discovery.ts`, and the comments that produce no block in `getCommentImpl` and `getFileComment` of `index.ts`.
- The opener, the closer, the names of tags, the escapes, and the code that hides a tag in `lexBlockComment2` of `blockLexer.ts`.
- The parts in `blockContent`, `exampleBlock`, `defaultBlockContent` and `inlineTag` of `parser.ts`.
- The name of a named tag in `extractTagName` of `tagName.ts`, and the modifier tags in `modifierTags` of `src/lib/utils/options/tsdoc-defaults.ts`.
- The header of `@categoryDescription` and `@groupDescription` in `Comment.splitPartsToHeaderAndBody` of `src/lib/models/Comment.ts`.

## Which comments are doc comments

- `/**` starts a doc comment in `.ts`, `.tsx`, `.mts` and `.cts` files, and so does an opener with more stars, such as `/***` ([Comment style]).
- `/**/` has no text.
  Ordinary block comments, `/*!` and line comments such as `///` are plain comments under the default style.
- A doc comment can follow code on its line ([Comment Discovery]).
- A comment with a block tag of `@license` or `@import` produces no block ([Doc Comments]).

## The text of a comment

The opener, the closer and the margin of each line are `Dropped` ([TSDoc]).
The summary runs to the first block tag, and each block tag starts a part.

## Tags

- A block tag starts a part only where it is the first element on its line ([Tag kinds][Tag kinds: block-tags]).
- A modifier tag consists of its name only, and the text after it remains in the current part ([Modifier tags]).
- An inline tag `{@name ...}` occurs inside a part ([Inline tags]).
  Tersely reports `malformed-doc-comment` at the `{` of an inline tag that no brace closes.
- The `\` of an escape before `{`, `}`, `@` or `/` is `Dropped`, and the other escapes are those of Markdown ([Escaping Comments]).
- A code span and a fenced code block contain no tag ([Code Blocks], [Escaping Comments]).

## Markdown and HTML

TypeDoc passes the text to markdown-it with HTML and `linkify` on ([Markdown options]).
The reader parses it with `comrak` 1.4.0 as CommonMark with the tables of GFM.
Where markdown-it parses it differently, the reader follows cmark-gfm.
TypeDoc 0.28.20 adds a rule for an alert such as `> [!NOTE]` to markdown-it, so the marker is `Dropped`.
The parts of Markdown and of HTML become what the [shared rules](../README.md#markdown) specify.
A description retains its text whatever its visibility or inheritance ([Rendering](../README.md#rendering)).

## What each part becomes

<!-- tersely-off[table]: each row pairs a part of the format with its kind and source. -->
| Part | Becomes | Scope | Source |
|---|---|---|---|
| The summary before the first block tag | `Prose` | Inherited | [Tag kinds][Tag kinds: block-tags] |
| The description of `@remarks`, `@privateRemarks`, `@deprecated`, `@returns` and its alias `@return`, `@throws`, `@yields`, `@summary`, `@since`, `@author` and `@see` | `Prose` | Inherited | [Remarks], [Private remarks], [Deprecated], [Returns], [Throws], [Summary], [Since], [Author], [See], [TSDoc @see], [TypeScript tags] |
| The content of `@this` after its type annotation | `Prose` | Inherited | [Param] ("this Parameters") |
| The category or group name on the first content line of `@categoryDescription` or `@groupDescription` | `Dropped` | | [Category], [Group], `Comment.splitPartsToHeaderAndBody` in `models/Comment.ts` |
| The description on the following lines of those tags | `Prose` | Inherited | [Category], [Group] |
| The first name of `@param`, `@typeParam`, `@template`, `@prop`, `@property`, `@callback` and `@typedef`, including brackets and an optional default, and the spaces and dashes after it | `Dropped` | | [Param], [Type parameter], [Template], [Property], `extractTagName` |
| A braced type annotation after a tag, before its name or description | `Dropped` | | [Preserved types] |
| The description after the name of a named tag, including one on a later line | `Prose` | Inherited | [Param], [Type parameter] |
| The title on the tag line of a fenced `@example`, and the text of a legacy `<caption>` on the first content line | `Prose` | `Heading(1)` | [Example], [TSDoc title], `exampleBlock` in `parser.ts` |
| The rest of a fenced `@example` outside its code | `Prose` | Inherited | [Example] |
| The code of an `@example`, including the whole body of an unfenced example, a modifier tag in it too, apart from its optional caption | No block | | [Example] |
| The body of `@defaultValue` or `@default` with no backtick code or inline tag | No block | | [Compatibility], `defaultBlockContent` in `parser.ts` |
| The description of a default value with backtick code or an inline tag | `Prose` | Inherited | [Default value] |
| The body of `@category`, `@group`, `@document`, `@module`, `@mergeModuleWith`, `@sortStrategy` and `@inheritDoc`, and of the four type controls `@inlineType`, `@preventInline`, `@expandType` and `@preventExpand` | No block | | [Category], [Group], [Document], [Module], [Merge module with], [Sort strategy], [Inherit doc], [Tags] |
| The body of `@type`, `@satisfies`, `@extends` and `@augments`: a type or a class name | No block | | [TypeScript tags], [JSDoc reference of TypeScript] |
| The body of `@jsx`: the name of a factory function | No block | | [TypeScript tags], [jsxFactory] in the reference of `tsconfig` |
| A modifier, a tag name, or the braces that enclose an inline tag | `Dropped` | | [Tag kinds] |
| The body of an unknown block or inline tag | `Prose` | Inherited | [Tags], [Places of prose](../README.md#places-of-prose) |
| The target of `{@link}`, `{@linkplain}` and `{@linkcode}` with no label | `Masked` | | [Link], [JSDoc] |
| The target of a link with a label | `Dropped` | | [Link] |
| The pipe before an explicit label | `Dropped` | | [Link], [JSDoc] |
| The explicit label of `{@link}`, `{@linkplain}` or `{@linkcode}`, after a pipe or whitespace | `Prose` | Inherited | [Link], [JSDoc] |
| The reference of `{@inheritDoc}` and `{@inheritdoc}`, the name of `{@label}`, and the arguments of `{@include}` and `{@includeCode}` | `Dropped` | | [Inherit doc], [Label], [Include], [jsDocCompatibility] |

<!-- tersely-on -->

## Patches

The reader adds these to the shared layer of Markdown:

- The text that `comrak` reads contains no brace and no name of an inline tag, and no head of a block tag (`Reader::markdown`, `Reader::inline`).
- The target of a link with no label, and a tag of `code-tags`, are one placeholder each in that text (`Reader::code`).
  `fill_placeholders` returns them as `Masked`.

## Quirks

Where the manual and the code of TypeDoc 0.28.20 differ, the reader follows the manual:

- A fence of tildes contains no tag, as a fence of backticks does ([Code Blocks]).
  `lexBlockComment2` in `blockLexer.ts` recognizes only a fence of backticks.
- A backslash escapes only `{`, `}`, `@` and `/`, and the other escapes are those of Markdown ([Escaping Comments]).
  `lexBlockComment2` also drops the backslash before a backtick.
- `{@inheritdoc}` is `{@inheritDoc}`, as `@inheritdoc` is `@inheritDoc` ([jsDocCompatibility]).
  `inlineTag` in `parser.ts` leaves the inline form an unknown tag.
- A block tag after other text on its line is text, as TSDoc says ([Tag kinds][Tag kinds: block-tags]).
  `blockContent` in `parser.ts` ends the content at any block tag.
- A bare URL is `Masked` by the GFM rule of the [shared rules](../README.md#masked), not by the `linkify` of markdown-it that TypeDoc enables.

## Settings of a project

- `typescript = "typedoc"` under `[doc-formats]` enables the format, and `typescriptreact = "typedoc"` enables it for `.tsx` files.
- `[doc-comments.typedoc]` names the tags that the project adds.
  The reader reads neither `tsdoc.json` nor the options `blockTags`, `inlineTags` and `modifierTags` of TypeDoc ([Unknown tags]).
  - `prose-tags` names a tag whose content is prose, and the reader parses the content as Markdown.
  - `code-tags` names a tag that is a word of code in a sentence, such as `@true`.
    An inline tag in that list is code as a whole.
  - `ignore-tags` names a block tag whose content is not prose, or an inline tag that is not prose.
    The content of a block tag extends to the next block tag.
- The name of a tag starts with an ASCII letter, contains ASCII letters, digits and `-`, and its case counts.
  The `@` before it is optional.
  A tag that TypeDoc defines by default, such as `remarks`, is an error of the configuration.
- [Tags of a project](../../../../docs/formats/index.md#tags-of-a-project) describes a name in two lists, and a label such as `Takes:`.
- Write code in a code span, in a fence, or in an indented block.
  The text of an `@example` without a fence is code already.
- No rule reads the text of `@category`, `@group`, `@type` and `@satisfies`.

[Comment style]: https://typedoc.org/documents/Options.Comments.html#commentstyle
[Comment Discovery]: https://typedoc.org/documents/Doc_Comments.html#comment-discovery
[Doc Comments]: https://typedoc.org/documents/Doc_Comments.html
[TSDoc]: https://tsdoc.org/pages/spec/overview/
[Escaping Comments]: https://typedoc.org/documents/Doc_Comments.html#escaping-comments
[Tags]: https://typedoc.org/documents/Tags.html
[Tag kinds: block-tags]: https://tsdoc.org/pages/spec/tag_kinds/#block-tags
[Modifier tags]: https://tsdoc.org/pages/spec/tag_kinds/#modifier-tags
[Inline tags]: https://tsdoc.org/pages/spec/tag_kinds/#inline-tags
[Code Blocks]: https://typedoc.org/documents/Doc_Comments.html#code-blocks
[Param]: https://typedoc.org/documents/Tags._param.html
[Remarks]: https://typedoc.org/documents/Tags._remarks.html
[Private remarks]: https://typedoc.org/documents/Tags._privateRemarks.html
[Deprecated]: https://typedoc.org/documents/Tags._deprecated.html
[Returns]: https://typedoc.org/documents/Tags._returns.html
[Throws]: https://typedoc.org/documents/Tags._throws.html
[Summary]: https://typedoc.org/documents/Tags._summary.html
[Since]: https://typedoc.org/documents/Tags._since.html
[Author]: https://typedoc.org/documents/Tags._author.html
[See]: https://typedoc.org/documents/Tags._see.html
[TSDoc @see]: https://tsdoc.org/pages/tags/see/
[TypeScript tags]: https://typedoc.org/documents/Tags.TypeScript_Tags.html
[Category]: https://typedoc.org/documents/Tags._category.html
[Group]: https://typedoc.org/documents/Tags._group.html
[Type parameter]: https://typedoc.org/documents/Tags._typeParam.html
[Template]: https://typedoc.org/documents/Tags._template.html
[Property]: https://typedoc.org/documents/Tags._property.html
[Preserved types]: https://typedoc.org/documents/Options.Comments.html#preservedtypeannotationtags
[Example]: https://typedoc.org/documents/Tags._example.html
[TSDoc title]: https://tsdoc.org/pages/tags/example/
[Compatibility]: https://typedoc.org/documents/Options.Comments.html#jsdoccompatibility
[Default value]: https://typedoc.org/documents/Tags._defaultValue.html
[Document]: https://typedoc.org/documents/Tags._document.html
[Module]: https://typedoc.org/documents/Tags._module.html
[Merge module with]: https://typedoc.org/documents/Tags._mergeModuleWith.html
[Sort strategy]: https://typedoc.org/documents/Tags._sortStrategy.html
[Inherit doc]: https://typedoc.org/documents/Tags.__inheritDoc_.html
[JSDoc reference of TypeScript]: https://www.typescriptlang.org/docs/handbook/jsdoc-supported-types.html
[jsxFactory]: https://www.typescriptlang.org/tsconfig/#jsxFactory
[Tag kinds]: https://tsdoc.org/pages/spec/tag_kinds/
[Link]: https://typedoc.org/documents/Tags.__link_.html
[JSDoc]: https://jsdoc.app/tags-inline-link
[Label]: https://typedoc.org/documents/Tags.__label_.html
[Include]: https://typedoc.org/documents/Tags.__include_.html
[jsDocCompatibility]: https://typedoc.org/documents/Options.Comments.html#jsdoccompatibility
[Markdown options]: https://typedoc.org/documents/Options.Output.html#markdownitoptions
[Unknown tags]: https://typedoc.org/documents/Tags.html#custom-tags
