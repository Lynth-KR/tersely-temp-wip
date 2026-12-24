# XML doc comments in C#

This reader reads only the places where the C# documentation asks for prose.
It parses the XML of a comment with roxmltree 0.21.2, and the Markdown of a CDATA section in `<remarks>` with comrak 1.4.0.
A project names the format with `csharp = "xmldoc"` under `[doc-formats]`, and the table of its elements is `[doc-comments.xmldoc]`.

## What the reader derives from the source

The reader has a grammar of its own, and it derives each of its rules from these sources:

- Annex D of the C# standard ([C# standard][C# standard: d2-introduction]) and the recommended tags of Learn ([Learn]).
- `Lexer.LexSyntaxTrivia`, `LexXmlDocComment` and `ScanXmlEntity` in `Lexer.cs` of Roslyn (.NET SDK 8.0.100), for the comments and the references.
- `WriteFormattedSingleLineComment`, `WriteFormattedMultiLineComment` and `FindMultiLineCommentPattern` in `DocumentationCommentCompiler.cs` of Roslyn (.NET SDK 8.0.100), for the margin.

## Which comments are doc comments

- `///` and `/** … */` document the declaration that follows, including any attributes on that declaration.
  Consecutive `///` lines form one comment ([C# standard][C# standard: d2-introduction]).
- Roslyn writes the doc comments of one declaration into one `member` element, with blank lines between them ([`GetDocumentationCommentTriviaFromSyntaxNode`], `DocumentationCommentCompiler.cs`).
  The reader does not join them: each run of lines that nothing separates is a separate block.
  Each block must be a well-formed XML fragment by itself.
  A blank line between two doc comments is a finding of `split-doc-comment`, at the first blank line.
  A plain comment between two doc comments is not a split.
  Doc comments that touch, such as a `///` run and a `/** */`, are two blocks and not a split.
- `////`, `/***`, `/**/` and `/*!` start plain comments, as in [Roslyn's lexer].
- A marker after code on its line starts a doc comment too.
  A `///` after code and the `///` lines under it are one comment, and one XML fragment.
  Both follow `Lexer.LexSyntaxTrivia` and `LexXmlDocComment` in `Lexer.cs` of Roslyn (.NET SDK 8.0.100).
- The reader accepts the doc comments from extraction without checking which declaration they document.

## The text of a comment

- The delimiters and the margin of each line are `Dropped` ([C# standard][C# standard: d2-introduction], [Learn]).
  The margin is what `WriteFormattedSingleLineComment`, `WriteFormattedMultiLineComment` and `FindMultiLineCommentPattern` in `DocumentationCommentCompiler.cs` of Roslyn (.NET SDK 8.0.100) remove.
- A delimited comment ends at the whole run of stars before the slash ([D.2]).
- A lone `\r` ends a line for Roslyn (`FormatComment`), and Tersely ends a line at a line feed only.
  So in a `/** */` comment a lone `\r` breaks the block and occupies no position, and the margin applies only after a line feed.
- A malformed XML fragment produces no block for the whole comment ([CS1570], [C# standard][C# standard: d2-introduction]).
  Tersely reports the rule `malformed-doc-comment` at the first fault.
  A fault is an error of `roxmltree`, or a processing instruction that `invalid_instruction` in `xml.rs` rejects ([rule](../../../../docs/rules/malformed-doc-comment.md)).
- A comment of more than 100 levels produces no block, as the [shared rules](../README.md#nesting) specify.
  Each element counts as a level, and so does each level of the [Markdown in `<remarks>`](#markdown-in-remarks).
- The references are those that `ScanXmlEntity` in `Lexer.cs` of Roslyn decodes: the five names of XML and the numeric references.
  Another name, such as `&nbsp;`, is a fault, as it is for `csc` 4.8 (CS1570) ([Character references](../README.md#character-references)).

## Markdown in `<remarks>`

Learn says that docfx processes the Markdown in a CDATA section of `<remarks>` ([remarks]).
So the reader parses the body of each such section with the shared Markdown grammar (`gfm::blocks_inside`, `comrak` 1.4.0 with the tables of GFM).
The parser of docfx 2.82.0 is Markdig 1.6.0, with the extensions of `UseDocfxExtensions` in `MarkdownExtensions.cs`.
The reader also reads the alerts of docfx, such as `> [!NOTE]`.
Their marker is `Dropped`.
The reader treats the syntax of the other extensions as Markdown text.
These are math (`$…$`), strikethrough (`~~x~~`), emoji (`:smile:`) and the other syntax of docfx, such as `> [!div class="x"]`.
The parts of the Markdown of such a section become what the [shared rules](../README.md#markdown) specify.
The levels of such a section, which the [shared rules](../README.md#nesting) name, count with the elements around it toward the limit of 100 levels.

## What each part becomes

The element names are case-sensitive.
Known names in the table are unqualified.
A row that applies inside a place of prose retains the scope of that place unless it names another scope.
Inside a place of prose, each of `<summary>`, `<remarks>`, `<returns>`, `<value>`, `<param>` and `<typeparam>` ends the block before it and after it.
So does each of `<exception>`, `<permission>`, `<safety>` and `<example>`.
At the top level, the reader treats `b`, `i`, `u`, `c`, `tt`, `see`, `a`, `paramref`, `typeparamref` and `br` as in a place of prose.
They remain in the block of the top-level text.
Bare URLs in the XML text become `Masked` in the unit step ([shared rules](../README.md#masked)), also in a comment that contains a [Markdown section](#markdown-in-remarks).

<!-- tersely-off[table]: each row pairs a part of the format with its kind and source. -->
| Part | Becomes | Scope | Source |
|---|---|---|---|
| The descriptions in `<summary>`, `<remarks>`, `<returns>` and `<value>` | `Prose` | `Paragraph` | [General tags], [member tags] |
| The descriptions in `<param>` and `<typeparam>` | `Prose` | `Paragraph` | [param], [typeparam] |
| The descriptions in `<exception>` and `<permission>` | `Prose` | `Paragraph` | [exception], [permission] |
| The contract or invariant in `<safety>` | `Prose` | `Paragraph` | [safety] |
| The explanation in `<example>` outside its code | `Prose` | `Paragraph` | [example] |
| The body of `<para>` inside a place of prose outside an item, with a block boundary on each side | `Prose` | `Paragraph` | [para] |
| The body of `<para>` inside an item, with a block boundary on each side | `Prose` | `ListItem` | [para] |
| `<br/>` inside a place of prose, also inside `<c>` or `<tt>` | `Break(Hard)` | | [br] |
| The `<description>` of an `<item>` in a list | `Prose` | `ListItem` | [D.3.7] |
| The text of an `<item>` outside its `<description>` and `<term>` | `Prose` | `ListItem` | [D.3.7], [Places of prose](../README.md#places-of-prose) |
| The `<term>` of an item | `Prose` | `ListItem` | [D.3.7], [Places of prose](../README.md#places-of-prose) |
| The `<listheader>` heading row of a list that is not a table, with the `<term>` and the `<description>` in it | `Prose` | `Paragraph` | [D.3.7], [Places of prose](../README.md#places-of-prose) |
| A `<list type="table">` and all its cells | No block | | [list], [Tables](../README.md#tables) |
| The body of `<b>`, `<i>` and `<u>` inside a place of prose | `Prose` | Inherited | [Formatting] |
| The body of `<c>` or `<tt>` inside a place of prose | `Masked` | | [c], [tt] |
| An element `<code>`, including one in `<example>` and one inside a sentence, with a block boundary on each side | No block | | [D.3.3], [code] |
| The label of `<see>`, `<a>` or `<seealso>` inside a place of prose | `Prose` | Inherited | [see], [a], [seealso] |
| The label of a `<seealso>` at the top level | `Prose` | `Paragraph` | [seealso] |
| The target of an unlabeled `<see>` (the first of `cref`, `href` and `langword`), of an unlabeled `<a>` (`href`), and of `<paramref>` or `<typeparamref>` (`name`), inside a place of prose | `Masked` | | [see], [a], [paramref], [typeparamref] |
| Tag syntax and attributes, including `name`, `cref`, `href` and `langword`, apart from the targets above | `Dropped` | | [References] |
| `<seealso>` without a label, `<inheritdoc>` and `<include>` | No block | | [Reuse] |
| CDATA delimiters and processing instructions | `Dropped` | | [XML syntax] |
| An XML comment, whose text is recorded in `markup` | No block | | [XML comments] |
| CDATA text inside a place of prose other than `<remarks>`, with references left literal | `Prose` | Inherited | [CDATA] |
| The body of a CDATA section inside `<remarks>` and outside an item, apart from one inside `<c>` or `<tt>` | `Prose` | `Paragraph`, `Heading(level)`, `ListItem` or `BlockQuote` | [remarks], [Markdown in `<remarks>`](#markdown-in-remarks), [Markdown](../README.md#markdown) |
| A paragraph of the body of such a CDATA section inside an item | `Prose` | `ListItem` | [remarks], [Markdown in `<remarks>`](#markdown-in-remarks) |
| The five named references of XML and the numeric references in prose | `Prose` | Inherited | [Character references](../README.md#character-references) |
| The text of an element that the documentation leaves undefined, including an HTML element outside the named set, within a place of prose | `Prose` | Inherited | [User-defined tags], [Places of prose](../README.md#places-of-prose) |
| The tags of such an element | `Dropped` | | [User-defined tags] |
| Text at the top level outside any element, the text of an unknown element at the top level, and text in a list outside its items | `Prose` | `Paragraph` | [Learn], [Places of prose](../README.md#places-of-prose) |
| The body of an element of `prose-tags` at the top level | `Prose` | `Paragraph` | [Settings of a project](#settings-of-a-project) |
| The body of an element of `prose-tags` inside a place of prose | `Prose` | Inherited | [Settings of a project](#settings-of-a-project) |
| The body of an element of `code-tags` | `Masked` | | [Settings of a project](#settings-of-a-project) |
| The body of an element of `ignore-tags` | No block | | [Settings of a project](#settings-of-a-project) |

<!-- tersely-on -->

The reader does not read the body of `<code>`, and its lines are code.

## Patches

- A paragraph of the Markdown of a CDATA section in `<remarks>` receives the scope of its place (`markdown` in `xmldoc/blocks.rs`).
  So it is a `ListItem` inside an item, as the table says.

## Quirks

- The GFM rules of the shared layer mask a bare URL in the Markdown of a CDATA section in `<remarks>`.
  The `AutoLinks` of Markdig, which docfx uses, do not decide it.
- The reader uses `roxmltree` 0.21.2, and these inputs produce a different result than in `csc` 4.8 (.NET SDK 8.0.100):
  - An element name that contains `U+2070`, `U+200C`, `U+203F` or a code point above `U+FFFF`, or that starts with a colon.
    Examples are `<⁰a/>`, `<a⁰/>`, `<𐀀a/>`, `<😀/>` and `<:a/>`.
    The reader finds no fault.
  - A numeric reference to a code point that is not a character of XML: `&#x110000;`, `&#xD800;` and `&#xDFFF;`.
    The reader finds no fault and leaves the reference as written.
  - The namespace rules of `XmlReader`, such as `<a xmlns:x=""/>`, `<a xmlns:p=""/>` and `<a xmlns:xmlns="u"/>`.
    The reader finds no fault.
  - A colon in the target of a processing instruction, such as `<?p:i data?>` and `<?x:ml d?>`.
    The reader finds no fault.
  - The prefixes `xml` and `xmlns` on an element, such as `<xml:a/>` and `<xmlns:a/>`.
    The reader reports a fault.

## Settings of a project

- `csharp = "xmldoc"` under `[doc-formats]` enables the format for the `///` and the `/** */` comments of C#.
- `[doc-comments.xmldoc]` names the elements that the project adds, such as `threadsafety`.
  - `prose-tags` names an element whose text is prose.
  - `code-tags` names an element whose text is code, as the text of `<c>` is.
  - `ignore-tags` names an element that is not prose, with its content.
- The name of an element starts with a letter or `_`, and contains letters, digits, `_`, `.` and `-`.
  It has no prefix, and its case counts.
  An element that the documentation defines, such as `summary`, is an error of the configuration.
- [Tags of a project](../../../../docs/formats/index.md#tags-of-a-project) describes a name in two lists, and a label such as `Takes:`.
- Write code in `<c>` or `<code>`.
  Markdown is text, except in a CDATA section in `<remarks>`.
- Write `&lt;` for a `<` that starts no tag.
  A comment that is not well-formed XML produces only the finding `malformed-doc-comment`, and no other rule reads it.

[C# standard: d2-introduction]: https://learn.microsoft.com/en-us/dotnet/csharp/language-reference/language-specification/documentation-comments#d2-introduction
[`GetDocumentationCommentTriviaFromSyntaxNode`]: https://github.com/dotnet/roslyn/blob/Visual-Studio-2022-Version-17.8/src/Compilers/CSharp/Portable/DocumentationComments/SourceDocumentationCommentUtils.cs
[Roslyn's lexer]: https://github.com/dotnet/roslyn/blob/Visual-Studio-2022-Version-17.8/src/Compilers/CSharp/Portable/Parser/Lexer.cs#L1890-L1934
[Learn]: https://learn.microsoft.com/en-us/dotnet/csharp/language-reference/xmldoc/#xml-comment-formats
[D.2]: https://learn.microsoft.com/en-us/dotnet/csharp/language-reference/language-specification/documentation-comments#d2-introduction
[CS1570]: https://learn.microsoft.com/en-us/dotnet/csharp/misc/cs1570
[remarks]: https://learn.microsoft.com/en-us/dotnet/csharp/language-reference/xmldoc/recommended-tags#remarks
[General tags]: https://learn.microsoft.com/en-us/dotnet/csharp/language-reference/xmldoc/recommended-tags#general-tags
[member tags]: https://learn.microsoft.com/en-us/dotnet/csharp/language-reference/xmldoc/recommended-tags#document-members
[param]: https://learn.microsoft.com/en-us/dotnet/csharp/language-reference/xmldoc/recommended-tags#param
[typeparam]: https://learn.microsoft.com/en-us/dotnet/csharp/language-reference/xmldoc/recommended-tags#typeparam
[exception]: https://learn.microsoft.com/en-us/dotnet/csharp/language-reference/language-specification/documentation-comments#d35-exception
[permission]: https://learn.microsoft.com/en-us/dotnet/csharp/language-reference/language-specification/documentation-comments#d311-permission
[safety]: https://learn.microsoft.com/en-us/dotnet/csharp/language-reference/xmldoc/recommended-tags#safety
[example]: https://learn.microsoft.com/en-us/dotnet/csharp/language-reference/xmldoc/recommended-tags#example
[para]: https://learn.microsoft.com/en-us/dotnet/csharp/language-reference/xmldoc/recommended-tags#para
[br]: https://learn.microsoft.com/en-us/dotnet/csharp/language-reference/xmldoc/recommended-tags#br
[D.3.7]: https://learn.microsoft.com/en-us/dotnet/csharp/language-reference/language-specification/documentation-comments#d37-list
[list]: https://learn.microsoft.com/en-us/dotnet/csharp/language-reference/xmldoc/recommended-tags#list
[Formatting]: https://learn.microsoft.com/en-us/dotnet/csharp/language-reference/xmldoc/recommended-tags#format-documentation-output
[c]: https://learn.microsoft.com/en-us/dotnet/csharp/language-reference/xmldoc/recommended-tags#c
[tt]: https://learn.microsoft.com/en-us/dotnet/csharp/language-reference/xmldoc/recommended-tags#a
[D.3.3]: https://learn.microsoft.com/en-us/dotnet/csharp/language-reference/language-specification/documentation-comments#d33-code
[code]: https://learn.microsoft.com/en-us/dotnet/csharp/language-reference/xmldoc/recommended-tags#code
[see]: https://learn.microsoft.com/en-us/dotnet/csharp/language-reference/xmldoc/recommended-tags#see
[a]: https://learn.microsoft.com/en-us/dotnet/csharp/language-reference/xmldoc/recommended-tags#a
[seealso]: https://learn.microsoft.com/en-us/dotnet/csharp/language-reference/xmldoc/recommended-tags#seealso
[paramref]: https://learn.microsoft.com/en-us/dotnet/csharp/language-reference/xmldoc/recommended-tags#paramref
[typeparamref]: https://learn.microsoft.com/en-us/dotnet/csharp/language-reference/xmldoc/recommended-tags#typeparamref
[References]: https://learn.microsoft.com/en-us/dotnet/csharp/language-reference/xmldoc/recommended-tags#generate-links-and-references
[Reuse]: https://learn.microsoft.com/en-us/dotnet/csharp/language-reference/xmldoc/recommended-tags#reuse-documentation-text
[XML syntax]: https://www.w3.org/TR/xml/#syntax
[XML comments]: https://www.w3.org/TR/xml/#sec-comments
[CDATA]: https://www.w3.org/TR/xml/#sec-cdata-sect
[User-defined tags]: https://learn.microsoft.com/en-us/dotnet/csharp/language-reference/xmldoc/recommended-tags#user-defined-tags
