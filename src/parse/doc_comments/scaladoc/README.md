# Scaladoc comments in Scala

This reader reads the doc comments of Scala in the syntax `markdown`, as Scaladoc 3.10.1 reads them.
It reads the macros, the cleaning and the tags with a port of the Scala 3.10.1 compiler and Scaladoc 3.10.1.
It reads the text with comrak 1.4.0, as CommonMark with the extensions of GFM.
A project names the format with `scala = "scaladoc"` under `[doc-formats]`, and the table of its tags is `[doc-comments.scaladoc]`.
Without that entry, a doc comment of Scala is a plain comment.

## What the reader derives from the source

The Scala 3 compiler and Scaladoc are under the Apache-2.0 license, and flexmark-java is under the BSD-2-Clause license.
The reader ports these parts of the Scala 3 compiler and Scaladoc 3.10.1, and of flexmark 0.64.8:

- `skipLineLead`, `tagIndex`, `startsWithTag`, `skipVariable` and `variableName` in `compiler/src/dotty/tools/dotc/util/CommentParsing.scala`, with `isVarPart` in `Chars.scala` of the same folder, for the sections of `@define` and the variables.
- The scan of `expandVariables` and `replaceInheritDocToInheritdoc` in `compiler/src/dotty/tools/dotc/core/Comments.scala`, for the places that expand.
- `clean` in `scaladoc/src/dotty/tools/scaladoc/tasty/comments/Cleaner.scala`, with the patterns of `CommentRegex.scala`.
- `preparse` in `scaladoc/src/dotty/tools/scaladoc/tasty/comments/Preparser.scala`.
- The block `{{{ }}}` of `WikiCodeBlockParser` in `scaladoc/src/dotty/tools/scaladoc/parsers/WikiCodeBlockParser.scala`.
- The link `[[...]]` of `WikiLinkLinkRefProcessor` in flexmark-ext-wikilink 0.64.8, with the nesting of `DocFlexmarkParser` and `splitWikiLink` in `DocFlexmarkExtension.scala`.
- The pairs of brackets of `parseCloseBracket` in `flexmark/src/main/java/com/vladsch/flexmark/parser/internal/InlineParserImpl.java`, for the brackets of a link `[[...]]`.
- The groups of a target in `QueryParser` in `scaladoc/src/dotty/tools/scaladoc/tasty/comments/Queries.scala`: a quoted identifier, and the parentheses and brackets of a signature.

The guide of Scaladoc names CommonMark with two extensions: the links and the code blocks of the wiki syntax ([Markdown]).
The reader reads each part with comrak 1.4.0, as cmark-gfm reads CommonMark with the tables, strikethrough, autolinks and task lists of GFM.
Where flexmark 0.64.8, which Scaladoc 3.10.1 uses, reads otherwise, the reader follows cmark-gfm.
The parts of Markdown become what the [shared rules](../README.md#markdown) say.

## Which comments are doc comments

- A comment that starts with `/**` is a doc comment ([Docstrings]).
  So `/***` starts one with the third star as text, and `/**/` is one with no text (`isDocComment` in `Comments.scala`).
- `/*`, `//` and `///` start plain comments.
- Block comments nest (`skipComment` in `Scanners.scala`).
  A `/**` that no `*/` closes extends to the end of the file, and the compiler reports an error (`skipComment`).
- Each doc comment is a text of its own, also one that precedes no definition.

## The text of a comment

The opener, the closer and the margin of a line are `Dropped` (`clean` in `Cleaner.scala`).
The margin is what `CleanCommentLine` in `CommentRegex.scala` matches.

The comment is the body, from its start to the first tag, and one part for each tag (`preparse`).
Each part is one text of Markdown.

## Tags

- A tag is a line that starts with `@` after blanks, outside a fence, a block `{{{ }}}` and a `<pre>` ([Docstrings]).
  Its text extends to the next tag.
- A tag does not start inside a code block of `CodeBlockStartRegex` and `CodeBlockEndRegex` in `CommentRegex.scala` (`preparse`).
  It does not start inside an HTML block of `<pre>` either, as CommonMark reads the block.
- `@param`, `@tparam`, `@throws`, `@groupdesc`, `@groupname` and `@groupprio` start with a name, and their text follows it.
- A blank line inside the text of a tag ends a paragraph, as in CommonMark ([Quirks](#quirks)).
- A tag after a section of `@define` is a tag too ([Quirks](#quirks)).

## Macros

- A section of `@define` is a section of `tagIndex` in `CommentParsing.scala` that starts with `@define`.
  Its first word is the name of the variable, and the rest is its definition ([Macros]).
- A variable is a `$` and the name that `skipVariable` reads with `isVarPart`, outside the backticks that `expandVariables` skips.
  A `$` after a `\` is text (`expandVariables`).
- `$super` is the main text of the comment of the parent.
- `@inheritdoc` and `{@inheritDoc}` are the text of the comment of the parent ([Explicit]).
- The reader does not expand a variable, and it does not inherit a comment.

## Cleaning

Scaladoc changes the inline tags of Javadoc before Markdown reads the text (`JavadocTags`).
The reader reads the text after that change.
The bytes that the change adds have no position in the source.

- `{@code}`, `{@literal}`, `{@value}`, `{@link}`, `{@linkplain}` and `{@docRoot}` become Markdown or HTML (`javadocReplacement`).
  Any other inline tag of Javadoc is text.
- An HTML tag is HTML of CommonMark, and the [shared rules](../README.md#html) read it ([Quirks](#quirks)).

## Links

- A link is `[[target]]` or `[[target text]]` ([Definition links]).
- A link is only in the text of a paragraph or a heading, as comrak 1.4.0 reads the blocks.
  Its brackets pair as `parseCloseBracket` of flexmark 0.64.8 pairs them.
- The target ends at the first space that no `\` escapes, outside the groups of `QueryParser` ([Quirks](#quirks)).
  A group is a quoted identifier, or a pair of parentheses or brackets.
- A link inside a code span or a code block is code.

## What each part becomes

<!-- tersely-off[table]: each row pairs a part of the format with its kind and source. -->
| Part | Becomes | Scope | Source |
|---|---|---|---|
| The `@` and the name of a tag | `Dropped` | | [Docstrings] |
| The name after `@param`, `@tparam`, `@throws`, `@groupdesc`, `@groupname` and `@groupprio` | `Dropped` | | [Docstrings] |
| The text after the name of `@param`, `@tparam`, `@throws`, `@groupdesc` and `@groupname` | `Prose` | `Paragraph`, `Heading(level)`, `ListItem` or `BlockQuote` | [Docstrings], [Markdown](../README.md#markdown) |
| The text of `@constructor`, `@return`, `@see`, `@note`, `@example` and `@deprecated` | `Prose` | `Paragraph`, `Heading(level)`, `ListItem` or `BlockQuote` | [Docstrings], [Markdown](../README.md#markdown) |
| The text of `@group`, `@author`, `@version`, `@since` and `@syntax`, and the text after the name of `@groupprio` | `Dropped` | | [Docstrings] |
| The text of a tag that the guide does not name, such as `@todo`, `@usecase` and `@hideImplicitConversion` | `Prose` | `Paragraph`, `Heading(level)`, `ListItem` or `BlockQuote` | [Places of prose](../README.md#places-of-prose), [Markdown](../README.md#markdown) |
| The name of `@define` | `Dropped` | | [Macros] |
| The definition of `@define` | `Prose` | `Paragraph`, `Heading(level)`, `ListItem` or `BlockQuote` | [Macros], [Places of prose](../README.md#places-of-prose), [Markdown](../README.md#markdown) |
| A variable, and `$super` | `Masked` | | [Macros], `expandVariables` |
| The `\` before a `$` | `Dropped` | | `expandVariables` |
| `@inheritdoc` and `{@inheritDoc}` | `Dropped` | | [Explicit] |
| `{@code`, `{@literal`, `{@value`, `{@link` and the `}` of each | `Dropped` | | `javadocReplacement` |
| The content of `{@code}`, `{@literal}`, `{@value}` and `{@link}` | `Masked` | | `javadocReplacement` |
| `{@linkplain` and its `}` | `Dropped` | | `javadocReplacement` |
| `{@docRoot}` | `Dropped` | | `javadocReplacement` |
| The brackets of a link | `Dropped` | | [Definition links] |
| The target of a link or of `{@linkplain}` with no text | `Masked` | | [Definition links], `javadocReplacement` |
| The target of a link or of `{@linkplain}` with text | `Dropped` | | [Definition links], `javadocReplacement` |
| The text of a link or of `{@linkplain}` | `Prose` | Inherited | [Definition links], `javadocReplacement` |
| A block `{{{ }}}` | No block | | [Markdown] |

<!-- tersely-on -->

A comment of more than 100 levels produces no block, as the [shared rules](../README.md#nesting) say.

## Patches

The reader adds these to the shared layer of Markdown:

- The text that `comrak` reads is the text after the cleaning of Scaladoc ([Cleaning](#cleaning)).
  A byte that the cleaning adds has no position in the source, and it is never `Prose`.
- A link `[[...]]` is one placeholder in the text that `comrak` reads.
  `wiki::restore` returns the bytes of the link ([Links](#links)).
- A block `{{{ }}}` is a code block in the text that `comrak` reads.
- A variable is one placeholder in the text that `comrak` reads.
  `wiki::restore` returns the bytes of the variable as `Masked` ([Macros](#macros)).

## Quirks

- The compiler 3.10.1 removes each section of `@define` and all text after it (`removeSections` in `CommentParsing.scala`).
  The guide does not mention this removal, so a tag after a section of `@define` retains its kind.
- `splitWikiLink` of Scaladoc 3.10.1 ends the target at the first space that no `\` escapes.
  The guide writes `[[meth(Int, Float)]]` as one target ([Why keep the Wiki syntax for links]).
  So a space in a group of `QueryParser` does not end a target.
- Scaladoc 3.10.1 retains only one text of a tag that accepts one text (`single`).
  It also retains only one text of a name that two tags share (`allSymsOneTag`).
  The reader reads each text.
- Scaladoc 3.10.1 discards the text of a tag that it does not know, such as `@usecase`.
  The reader reads it as a [place of prose](../README.md#places-of-prose).
- `cleanHtml` of Scaladoc 3.10.1 removes or rewrites most HTML tags before Markdown reads the text.
  It reads the `<=` of `0 <= n` as a tag too, and it removes the text up to the next `>`.
  It recognizes no code span, so it also removes the `<pid>` of `` `<pid>` ``.
  The guide says that the text is CommonMark ([Markdown]), so the reader follows the guide and reads each tag as CommonMark does.
- `Preparser.scala` removes a blank line inside the text of a tag, so Scaladoc reads two paragraphs as one.
  The reader follows the guide and retains the line.
- A comment with `@syntax wiki` is Markdown too.
- Flexmark 0.64.8 reads footnotes such as `[^1]`, emoji such as `:smile:` and a front matter of YAML.
  They are `Prose` as written.

## Settings of a project

- `scala = "scaladoc"` under `[doc-formats]` enables the format for the files of Scala.
- `[doc-comments.scaladoc]` names the tags that the project adds, such as `@todo` or `@usecase`.
  - `prose-tags` names a tag whose content is prose.
  - `code-tags` names a tag whose content is code.
  - `ignore-tags` names a tag whose content is not prose.
- The name of a tag contains no blank.
  The case of the name counts.
  The `@` before the name is optional.
  A tag that the guide of Scaladoc names, such as `param` or `define`, is an error of the configuration.
- [Tags of a project](../../../../docs/formats/index.md#tags-of-a-project) describes a name in two lists, and a label such as `Takes:`.
- Write code in a code span, in a fence, or between `{{{` and `}}}`.
  The `<Int>` of `List<Int>` is an HTML tag, so write the type in a code span.
- No rule reads the content of `@group`, `@author`, `@version`, `@since` and `@syntax`.

[Docstrings]: https://docs.scala-lang.org/scala3/guides/scaladoc/docstrings.html#tags
[Markdown]: https://docs.scala-lang.org/scala3/guides/scaladoc/docstrings.html#markdown
[Definition links]: https://docs.scala-lang.org/scala3/guides/scaladoc/linking.html#definition-links
[Why keep the Wiki syntax for links]: https://docs.scala-lang.org/scala3/guides/scaladoc/linking.html#why-keep-the-wiki-syntax-for-links
[Macros]: https://docs.scala-lang.org/scala3/guides/scaladoc/docstrings.html#macros
[Explicit]: https://docs.scala-lang.org/scala3/guides/scaladoc/docstrings.html#explicit
