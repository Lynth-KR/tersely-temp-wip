# DocC comments in Swift and Objective-C

This reader reads the doc comments of Swift, Objective-C and Objective-C++ as DocC reads them.
It also reads the `.md` files of a folder whose name ends in `.docc`.
It parses the Markdown of DocC with comrak 1.4.0.
It reads the callouts, the term lists, the block directives and the Doxygen commands of DocC with ports of swift-markdown ea1d88b and swift-docc eef84f8.
A project names the format with `swift = "docc"`, `objective-c = "docc"` or `objective-cpp = "docc"` under `[doc-formats]`.
The table of its callouts is `[doc-comments.docc]`.

Apple has supported DocC for the API documentation of Objective-C since Xcode 14, and for that of C++ since Xcode 16.
So DocC is the format of Objective-C and Objective-C++ too.

## What the reader derives from the source

Swift, swift-markdown and swift-docc are under the Apache License 2.0 with the Runtime Library Exception.
LLVM is under the Apache License v2.0 with LLVM Exceptions.
The reader ports these parts:

- `MarkupContext::getLineList` of `lib/Markup/LineList.cpp` and `Symbol::serializeDocComment` of `lib/SymbolGraphGen/Symbol.cpp` of the Swift compiler snapshot 2026-12-01-a, and `linesWithoutLeadingWhitespace` of `Sources/SwiftDocC/Model/DocumentationNode.swift` of swift-docc eef84f8.
- `RawComment::getFormattedLines` of `clang/lib/AST/RawCommentList.cpp` and `Lexer::lex` and `Lexer::skipLineStartingDecorations` of `clang/lib/AST/CommentLexer.cpp` of LLVM 23.1.7, for Objective-C and Objective-C++.
- The first phase of `Sources/Markdown/Parser/BlockDirectiveParser.swift` of swift-markdown ea1d88b, which splits the lines into runs of Markdown, block directives and Doxygen commands.
- `TaggedListItemExtractor` of `Sources/SwiftDocC/Utility/MarkupExtensions/ListItemExtractor.swift` of swift-docc eef84f8, and `Aside.swift` of swift-markdown ea1d88b, for the callouts and the asides.

swift-markdown ea1d88b parses Markdown with swift-cmark (cmark-gfm 0.29.0.gfm.13), and the reader uses comrak 1.4.0.
The reader uses tables, strikethrough and task lists, as swift-markdown does.
The reader retains source punctuation and does not resolve links ([Rendering](../README.md#rendering)).

## Which comments are doc comments

- `///` and `/** ... */` document the symbol after the comment ([single line], [block comment]).
  A run of adjacent doc lines is one comment.
- In Swift, [`getCommentKind`][comment kind] of the compiler determines which comments are doc comments, and [`getLineList`][compiler margin] removes their markers.
  `//!` and `/*!` are plain comments there, and doc comments in Objective-C and Objective-C++.
  `/**/` is a doc comment with no text, so a blank line above it starts a new group of comments.
- In Swift, `////` and `///*` are doc comments too.
  The text of the first starts with `/` and that of the second with `*` ([`getLineList`][compiler margin]).
- In Objective-C and Objective-C++, `////`, `/***` and `/**/` are plain comments, because they open the frame of a banner.
  Clang reads them as doc comments.
- A doc marker after code on its line starts a doc comment too.
  A `///` after code and the `///` lines under it are one comment ([`toRawComment`][comment group]).
- The compiler also reads the doc comments of one group as one comment when only plain comments are between them ([`toRawComment`][comment group]).
  A blank line above a doc comment starts a new group, and one above a plain comment does not.
  The reader does not join them: each run of doc comments that nothing splits is a separate block.
  A plain comment between two doc comments of one group splits them, and the split is a finding of `split-doc-comment`.
  The finding is located at the first plain comment or blank line after the first doc comment.
  Doc comments that touch are two blocks and not a split, such as `///` and a `/** */` on the next line.

## The text of a comment

In Swift, the marker pages do not specify the removal of the margin and the indent.
The compiler and DocC define it: [`getLineList`, `measureASCIIArt` and `measureIndentation`][compiler margin], [`Symbol::serializeDocComment`][symbol graph] and [`linesWithoutLeadingWhitespace`][DocC indent].
In Objective-C and Objective-C++, `RawComment::getFormattedLines` of `clang/lib/AST/RawCommentList.cpp` and `Lexer::lex` and `Lexer::skipLineStartingDecorations` of `clang/lib/AST/CommentLexer.cpp` of LLVM 23.1.7 remove the markers and the indent before [`linesWithoutLeadingWhitespace`][DocC indent].
The reader removes the bytes that those functions remove, and each removed byte is `Dropped`.
A `.md` file of a `.docc` folder has no marker, margin or indent to remove, and its lines are the lines of the text.

## Callouts

A callout is an item of a bullet list directly under the document that [`TaggedListItemExtractor`][extractor] removes from the list.
Descriptions retain their Markdown blocks, and the callout label opens no separate block.
Nested headings, lists, block quotes and images retain their own scopes.
A task item that opens with a callout name, such as `- [x] Note:`, is that callout ([`TaggedListItemExtractor.visitDocument`][extractor]).

## What each part becomes

The parts of Markdown become what the [shared rules](../README.md#markdown) specify, and the table states what DocC adds.
Inside a place of prose, other text remains `Prose` as written.

<!-- tersely-off[table]: each row pairs a part of the format with its kind and source. -->
| Part | Becomes | Scope | Source |
|---|---|---|---|
| An ordinary ordered or unordered list item, including a task, and the term and definition in `- Term name: definition` | `Prose` | `ListItem` | [formatting], [task lists] |
| The description of a bullet or quote aside such as `Note`, `Important`, `Warning`, `Tip` or `Experiment` | `Prose` | `BlockQuote` | [asides] |
| The label and its colon in a quote that opens with `Note`, `Important`, `Warning`, `Tip` or `Experiment`, or with a name of the Quick Help callouts in the rows below, or with `Throws`, in any case | `Dropped` | | [asides], [Quick Help callouts], [`Aside.parseAsideTag`][aside source] |
| Any other text before the first colon of a quote | `Prose` | `BlockQuote` | [asides] |
| The descriptions of `Attention`, `Bug`, `Complexity`, `Invariant`, `Postcondition`, `Precondition`, `Remark`, `Requires` and `ToDo` | `Prose` | `BlockQuote` | [Quick Help callouts] |
| `Author`, `Authors`, `Copyright`, `Date`, `SeeAlso`, `Since` and `Version`, including their continuations | No block | | [Author], [Since], [See Also], [Quick Help callouts] |
| The label and its one name in `- Parameter x:`, and the text before the first colon of an immediate child bullet of `- Parameters:` | `Dropped` | | [parameters] |
| The description of a standalone or nested parameter | `Prose` | `Paragraph` | [parameters] |
| The `Parameters:` label | `Dropped` | | [parameters] |
| Text on the `Parameters:` item itself | `Prose` | `Paragraph` | [parameters], [`extractInnerTagOutline`][outline] |
| The other blocks of the `Parameters:` item, and its child bullets without a qualifying label | `Prose` | `Paragraph`, `Heading(level)`, `ListItem` or `BlockQuote` | [parameters], [`extractInnerTagOutline`][outline], [Markdown](../README.md#markdown) |
| `Returns:` and `Throws:` labels | `Dropped` | | [returns], [throws] |
| The description after `Returns:` | `Prose` | `Paragraph` | [returns] |
| The description after `Throws:` | `Prose` | `Paragraph` | [throws], [`TaggedListItemExtractor.visitDocument`][extractor] |
| The command and any parameter name in `@brief`, `@abstract`, `@discussion`, `@note`, `@param`, `@return`, `@returns` and `@result`, also with `\` | `Dropped` | | [`parseDoxygenCommandOpening`][doxygen source] |
| The descriptions of those commands | `Prose` | `Paragraph` | [`ParseContainerStack.accept`][doxygen ends] |
| The text of an ordinary link or a labeled DocC link such as `[guide](doc:Guide)` | `Prose` | Inherited | [symbol links], [CommonMark links] |
| A code span and the path in a symbol link in double backticks | `Masked` | | [formatting], [symbol links] |
| The address of an angle autolink, including `doc:Guide` in `<doc:Guide>` | `Masked` | | [symbol links], [CommonMark autolinks] |
| A bare URL in prose | `Prose` | Inherited | [`MarkupParser.parseString`][parse string], [Masked](../README.md#masked) |
| `Term` and its colon in a term list item | `Dropped` | | [formatting] |
| A directive name, its `@`, arguments without prose, parentheses and braces | `Dropped` | | [DocC directives] |
| The rest of the line of a directive that opens with no `(` and no `{`, such as `@see Other thing` | `Prose` | `Paragraph` | [`parseBlockDirectiveOpening`][directive source] |
| The text after the `{` on the line that opens a directive | `Prose` | `Paragraph` | [`parseContentsEnd`][directive end] |
| The Markdown bodies of `@Comment`, `@DeprecationSummary` and `@Small` | `Prose` | `Paragraph`, `Heading(level)`, `ListItem` or `BlockQuote` | [Comment], [DeprecationSummary], [Small], [DocC directives], [Markdown](../README.md#markdown) |
| A media caption and the Markdown content inside `@Column` and `@Tab` | `Prose` | `Paragraph`, `Heading(level)`, `ListItem` or `BlockQuote` | [Row], [Column], [Tab], [TabNavigator], [DocC directives], [Markdown](../README.md#markdown) |
| The displayed name of `@Tab` | `Prose` | `Paragraph` | [Tab] |
| Media alternative text in directive arguments | `Prose` | `AltText` | [Image], [Video], [PageImage] |
| A metadata value | No block | | [Metadata] |
| The body of an unknown directive | `Prose` | `Paragraph`, `Heading(level)`, `ListItem` or `BlockQuote` | [DocC directives], [Places of prose](../README.md#places-of-prose), [Markdown](../README.md#markdown) |

<!-- tersely-on -->

## Patches

The reader walks the tree of comrak 1.4.0 for each run of Markdown itself, not with `gfm::blocks_of`.
`Reader::markdown` in `docc.rs` and `Walk` in `docc/markdown.rs` do that walk.
The shared code finds the source of each node (`markdown/node_source.rs`) and counts the levels (`markdown/levels.rs`).
The walk adds the callouts, the asides and the term lists of DocC.
The block directive parser adds the block directives and the Doxygen commands.
The table above states what they become.
The walk reads HTML with the shared HTML grammar (`html::parse_blocks`).

## Quirks

- The description after `Throws:` is a paragraph, as the guide describes it ([throws]).
  `TaggedListItemExtractor.visitDocument` of swift-docc eef84f8 treats the item as an aside.
- Only `Returns`, `Parameters` and `Parameter` with one name are callouts, as the guide shows them ([returns], [parameters]).
  `KnownTag.init` of swift-docc eef84f8 uses the first word of the name, so `- Returns the page` and `- Parameter x y` are `Prose` here.
- The label of a block quote names a kind only when a page names that kind ([asides], [Quick Help callouts]).
  `parseAsideTag` of `Aside.swift` of swift-markdown ea1d88b accepts any text before the first colon, so `> See: x` is `Prose` here.
- The kind of a value in a block quote ignores the case, as the guide says of the type of an aside ([asides]).
  `Aside.init(BlockQuote)` of swift-markdown ea1d88b compares it exactly, so `> author:` contains a value here.
- `Aside.Kind` of swift-markdown ea1d88b contains `MutatingVariant` and `NonMutatingVariant`, which no page names.
  An item with such a name is an ordinary list item.
- The text of the `Parameters:` item, its other blocks and its child bullets without a label are `Prose`.
  `extractInnerTagOutline` of swift-docc eef84f8 drops them ([outline]).

swift-cmark and comrak 1.4.0 parse two inputs differently, and the reader follows comrak:

- Emphasis next to a Unicode symbol, such as `*£*bravo` or `foo*€*`, is emphasis in swift-cmark and text in comrak, so its marks remain `Prose`.
- An inline attribute, `^[text](rainbow: 'extreme')`, is a separate node in swift-cmark ([`inlines.c`][cmark attributes]).
  comrak parses a link, so the `^` remains `Prose`.

## Settings of a project

- `swift = "docc"`, `objective-c = "docc"` and `objective-cpp = "docc"` under `[doc-formats]` enable the format for each language.
- `[doc-comments.docc]` names the callouts that the project adds, such as the `Safety` of `- Safety: Call it on the main thread.`.
  - `prose-tags` names a callout whose description is prose.
  - `code-tags` names a callout whose description is code.
  - `ignore-tags` names a callout whose description is not prose.
- The name of a callout is the text before the first colon of a bullet item directly under the document.
  It can contain blanks but no colon, and its case does not count.
  A callout of DocC, such as `Note`, is an error of the configuration.
- [Tags of a project](../../../../docs/formats/index.md#tags-of-a-project) describes a name in two lists, and a label such as `Takes:`.
- Write code in a code span, in a fence, or in an indented block.
- `- See:` and `- Return:` are ordinary list items, because the callouts are `SeeAlso` and `Returns`.
- No rule reads the callouts `Author`, `Authors`, `Copyright`, `Date`, `SeeAlso`, `Since` and `Version`.

[single line]: https://developer.apple.com/library/archive/documentation/Xcode/Reference/xcode_markup_formatting_ref/SingleLineComment.html
[block comment]: https://developer.apple.com/library/archive/documentation/Xcode/Reference/xcode_markup_formatting_ref/ComentBlock.html
[comment kind]: https://github.com/swiftlang/swift/blob/swift-DEVELOPMENT-SNAPSHOT-2026-12-01-a/lib/AST/RawComment.cpp#L35-L54
[comment group]: https://github.com/swiftlang/swift/blob/swift-DEVELOPMENT-SNAPSHOT-2026-12-01-a/lib/AST/RawComment.cpp#L69-L125
[compiler margin]: https://github.com/swiftlang/swift/blob/swift-DEVELOPMENT-SNAPSHOT-2026-12-01-a/lib/Markup/LineList.cpp#L46-L145
[symbol graph]: https://github.com/swiftlang/swift/blob/swift-DEVELOPMENT-SNAPSHOT-2026-12-01-a/lib/SymbolGraphGen/Symbol.cpp#L380-L405
[DocC indent]: https://github.com/swiftlang/swift-docc/blob/eef84f8bd298285565738151b30b1b45b9b0ae1c/Sources/SwiftDocC/Model/DocumentationNode.swift#L1127-L1155
[extractor]: https://github.com/swiftlang/swift-docc/blob/eef84f8bd298285565738151b30b1b45b9b0ae1c/Sources/SwiftDocC/Utility/MarkupExtensions/ListItemExtractor.swift#L63-L150
[outline]: https://github.com/swiftlang/swift-docc/blob/eef84f8bd298285565738151b30b1b45b9b0ae1c/Sources/SwiftDocC/Utility/MarkupExtensions/ListItemExtractor.swift#L363-L380
[aside source]: https://github.com/swiftlang/swift-markdown/blob/ea1d88be47afe8a731b3971d7b3fb7a3a6db1a5a/Sources/Markdown/Interpretive%20Nodes/Aside.swift#L181-L250
[directive source]: https://github.com/swiftlang/swift-markdown/blob/ea1d88be47afe8a731b3971d7b3fb7a3a6db1a5a/Sources/Markdown/Parser/BlockDirectiveParser.swift#L831-L864
[cmark attributes]: https://github.com/swiftlang/swift-cmark/blob/437611671145d47e6d9679761b8a5987766f4ae5/src/inlines.c#L1204
[parse string]: https://github.com/swiftlang/swift-markdown/blob/ea1d88be47afe8a731b3971d7b3fb7a3a6db1a5a/Sources/Markdown/Parser/CommonMarkConverter.swift#L417-L434
[directive end]: https://github.com/swiftlang/swift-markdown/blob/ea1d88be47afe8a731b3971d7b3fb7a3a6db1a5a/Sources/Markdown/Parser/BlockDirectiveParser.swift#L168-L201
[doxygen source]: https://github.com/swiftlang/swift-markdown/blob/ea1d88be47afe8a731b3971d7b3fb7a3a6db1a5a/Sources/Markdown/Parser/BlockDirectiveParser.swift#L866-L921
[doxygen ends]: https://github.com/swiftlang/swift-markdown/blob/ea1d88be47afe8a731b3971d7b3fb7a3a6db1a5a/Sources/Markdown/Parser/BlockDirectiveParser.swift#L926-L1061
[formatting]: https://www.swift.org/documentation/docc/formatting-your-documentation-content
[asides]: https://www.swift.org/documentation/docc/other-formatting-options#Add-Notes-and-Other-Asides
[symbol links]: https://www.swift.org/documentation/docc/linking-to-symbols-and-other-content
[Quick Help callouts]: https://developer.apple.com/library/archive/documentation/Xcode/Reference/xcode_markup_formatting_ref/MarkupFunctionality.html
[Author]: https://developer.apple.com/library/archive/documentation/Xcode/Reference/xcode_markup_formatting_ref/Author.html
[Since]: https://developer.apple.com/library/archive/documentation/Xcode/Reference/xcode_markup_formatting_ref/Since.html
[See Also]: https://developer.apple.com/library/archive/documentation/Xcode/Reference/xcode_markup_formatting_ref/SeeAlso.html
[parameters]: https://developer.apple.com/documentation/xcode/writing-symbol-documentation-in-your-source-files#Describe-the-parameters-of-a-method
[returns]: https://developer.apple.com/documentation/xcode/writing-symbol-documentation-in-your-source-files#Describe-the-return-value-of-a-method
[throws]: https://developer.apple.com/documentation/xcode/writing-symbol-documentation-in-your-source-files#Describe-the-thrown-errors-of-a-method
[task lists]: https://github.github.com/gfm/#task-list-items-extension-
[CommonMark links]: https://spec.commonmark.org/0.31.2/#links
[CommonMark autolinks]: https://spec.commonmark.org/0.31.2/#autolinks
[DocC directives]: https://www.swift.org/documentation/docc/api-reference-syntax
[Comment]: https://www.swift.org/documentation/docc/comment
[DeprecationSummary]: https://www.swift.org/documentation/docc/deprecationsummary
[Image]: https://www.swift.org/documentation/docc/image
[Video]: https://www.swift.org/documentation/docc/video
[PageImage]: https://www.swift.org/documentation/docc/pageimage
[Small]: https://www.swift.org/documentation/docc/small
[Row]: https://www.swift.org/documentation/docc/row
[Column]: https://www.swift.org/documentation/docc/column
[Tab]: https://www.swift.org/documentation/docc/tab
[TabNavigator]: https://www.swift.org/documentation/docc/tabnavigator
[Metadata]: https://www.swift.org/documentation/docc/metadata


