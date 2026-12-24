# KDoc comments in Kotlin

This reader reads the doc comments of Kotlin as KDoc, as Dokka 2.3.1 reads them.
It reads the block tags of KDoc in Kotlin 2.5.0 with a port of the lexer of KDoc.
It parses the text with comrak 1.4.0, as CommonMark with the tables, strikethrough, autolinks and task lists of GFM.
A project names the format with `kotlin = "kdoc"` under `[doc-formats]`, and the table of its tags is `[doc-comments.kdoc]`.
Without that entry, a doc comment of Kotlin is a plain comment.

## What the reader derives from the source

Dokka runs the lexer and the parser of the Kotlin compiler 2.5.0, which are under the Apache-2.0 license.
The reader ports these parts of them:

- The lexer in `KDoc.flex`, with the merge and the check of a fence in `KDocLexer.java`.
- The end of a part in `KDocParser.java`, and the names of `KDocKnownTag.kt`.
- `getContent`, `trimCommonIndent`, `isIndented` and the subject of a tag in `KDocTag.kt`.
- The content of a section in `KDocSection.kt`.

The page names "regular Markdown syntax" ([Inline markup]).
The reader parses each part with `comrak` 1.4.0, as cmark-gfm parses CommonMark with the tables, strikethrough, autolinks and task lists of GFM.
Where intellij-markdown 0.7.10 parses it differently ([Dokka 2.3.1]), the reader follows cmark-gfm.
The parts of Markdown become what the [shared rules](../README.md#markdown) specify.

## Which comments are doc comments

- `/**` starts a doc comment in a `.kt` or `.kts` file ([KDoc syntax]).
  `/***` starts one too, with the third star as text, and `/***/` is a doc comment with no text ([lexer][KDoc lexer]).
- `/**/`, `/*!`, `/*` and line comments such as `//` and `///` are plain comments ([lexer][Kotlin lexer]).
- Block comments nest, so a `/*` inside a doc comment opens a level that its own `*/` closes ([grammar]).
- A marker after code on its line starts a doc comment too.
- The reader reads every doc comment, also the first of two in a row, which the tool drops.

## The text of a comment

The opener, the closer and the margin of blanks and stars are `Dropped` ([KDoc syntax]).
So are the blanks that `getContent` removes.
The comment is the main description, from its start to the first block tag, and one part for each block tag.
Each part is one text of Markdown, with its own link definitions.
A tag right after `/**` is a part, and the main description is then empty ([KDocSection]).

## Block tags

A block tag starts a line of the text with `@` ([KDoc syntax]), and a part runs to the next block tag.
The twelve tags of KDoc match without regard to ASCII case ([tags]).
`@return[label]` has no subject, so `[label]` is a link at the start of its description.

## Markdown of KDoc

- An alert such as `> [!NOTE]` is a block quote whose marker is `Dropped`.
  The parser of Dokka 2.3.1 reads it as an alert.
  Dokka then shows the marker as text, which is [rendering](../README.md#rendering).
- Math such as `$x$` and a footnote such as `[^1]` are `Prose` as written.
- A Javadoc inline tag such as `{@link Other}` is `Prose` as written.
- A comment of more than 100 levels produces no block, as the [shared rules](../README.md#nesting) specify.

## What each part becomes

<!-- tersely-off[table]: each row pairs a part of the format with its kind and source. -->
| Part | Becomes | Scope | Source |
|---|---|---|---|
| The `@` and the name of a block tag | `Dropped` | | [KDoc syntax] |
| The subject of `@param`, `@property`, `@throws`, `@exception`, `@see` and `@sample`: a name | `Dropped` | | [param], [property], [throws], [see], [sample] |
| The content after the subject of `@param`, `@property`, `@throws` and `@exception` | `Prose` | `Paragraph`, `Heading(level)`, `ListItem` or `BlockQuote` | [param], [property], [throws], [Markdown](../README.md#markdown) |
| The content of `@return`, `@receiver` and `@constructor` | `Prose` | `Paragraph`, `Heading(level)`, `ListItem` or `BlockQuote` | [return], [receiver], [constructor], [Markdown](../README.md#markdown) |
| The content of `@author` and `@since` | No block | | [author], [since] |
| The content after the name of `@see` and `@sample` | `Prose` | `Paragraph`, `Heading(level)`, `ListItem` or `BlockQuote` | [see], [sample], [Places of prose](../README.md#places-of-prose), [Markdown](../README.md#markdown) |
| The content of `@suppress` | `Prose` | `Paragraph`, `Heading(level)`, `ListItem` or `BlockQuote` | [suppress], [Places of prose](../README.md#places-of-prose), [Markdown](../README.md#markdown) |
| The content of any other tag, such as `@deprecated` | `Prose` | `Paragraph`, `Heading(level)`, `ListItem` or `BlockQuote` | [Block tags], [Places of prose](../README.md#places-of-prose), [Markdown](../README.md#markdown) |
| A name in brackets with no definition, of the form of the subject of a tag in `KDoc.flex` | `Masked` | | [Links to elements] |

<!-- tersely-on -->

## Patches

A name in brackets with no definition is a reference, by `lexer::is_name` as the `names` of `MARKDOWN` (the table above).
The reader adds nothing else to the shared layer of Markdown.

## Quirks

None.

## Settings of a project

- `kotlin = "kdoc"` under `[doc-formats]` enables the format for the files of Kotlin.
- `[doc-comments.kdoc]` names the block tags that the project adds.
  - `prose-tags` names a tag whose content is prose.
  - `code-tags` names a tag whose content is code.
  - `ignore-tags` names a tag whose content is not prose.
- The name of a tag starts with a letter, `_` or `$`, and it can also contain the digits 0 to 9.
  The case of the name counts.
  The `@` before the name is optional.
  KDoc ignores the case of its own tags.
  So a tag of KDoc, such as `param`, is an error of the configuration in any letter case.
- [Tags of a project](../../../../docs/formats/index.md#tags-of-a-project) describes a name in two lists, and a label such as `Takes:`.
- Write code in a code span, in a fence, or in an indented block.
  A name in brackets, such as `[Foo.bar]`, is code too.
- No rule reads the content of `@author` and `@since`.

[Inline markup]: https://kotlinlang.org/docs/kotlin-doc.html#inline-markup
[Dokka 2.3.1]: https://github.com/Kotlin/dokka/blob/v2.3.1/dokka-subprojects/analysis-markdown-jb/src/main/kotlin/org/jetbrains/dokka/analysis/markdown/jb/MarkdownParser.kt#L37
[KDoc syntax]: https://kotlinlang.org/docs/kotlin-doc.html#kdoc-syntax
[KDoc lexer]: https://github.com/JetBrains/kotlin/blob/v2.5.0/compiler/psi/parser/src/org/jetbrains/kotlin/kdoc/lexer/KDoc.flex#L368-L372
[Kotlin lexer]: https://github.com/JetBrains/kotlin/blob/v2.5.0/compiler/psi/parser/src/org/jetbrains/kotlin/lexer/Kotlin.flex#L220-L222
[grammar]: https://kotlinlang.org/spec/syntax-and-grammar.html#whitespace-and-comments
[KDocSection]: https://github.com/JetBrains/kotlin/blob/v2.5.0/compiler/psi/psi-api/src/org/jetbrains/kotlin/kdoc/psi/impl/KDocSection.kt#L41-L42
[tags]: https://github.com/JetBrains/kotlin/blob/v2.5.0/compiler/psi/psi-api/src/org/jetbrains/kotlin/kdoc/parser/KDocKnownTag.kt#L21-L45
[param]: https://kotlinlang.org/docs/kotlin-doc.html#param-name
[property]: https://kotlinlang.org/docs/kotlin-doc.html#property-name
[throws]: https://kotlinlang.org/docs/kotlin-doc.html#throws-class-exception-class
[return]: https://kotlinlang.org/docs/kotlin-doc.html#return
[receiver]: https://kotlinlang.org/docs/kotlin-doc.html#receiver
[constructor]: https://kotlinlang.org/docs/kotlin-doc.html#constructor
[author]: https://kotlinlang.org/docs/kotlin-doc.html#author
[since]: https://kotlinlang.org/docs/kotlin-doc.html#since
[see]: https://kotlinlang.org/docs/kotlin-doc.html#see-identifier
[sample]: https://kotlinlang.org/docs/kotlin-doc.html#sample-identifier
[suppress]: https://kotlinlang.org/docs/kotlin-doc.html#suppress
[Block tags]: https://kotlinlang.org/docs/kotlin-doc.html#block-tags
[Links to elements]: https://kotlinlang.org/docs/kotlin-doc.html#links-to-elements
