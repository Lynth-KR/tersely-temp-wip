# Javadoc comments in Java

This reader reads the doc comments of Java: HTML in `/** */`, and CommonMark with tables in `///` (JEP 467).
It reads both as the doc comment spec of the standard doclet defines them.
Java projects that started in 2025 and 2026 still write nearly all their doc comments as `/** */` with HTML.
So that form is a de facto standard of Java, beside `///`.
It reads the tags with a scanner of its own and the HTML with html5gum 0.9.2.
It parses the Markdown with comrak 1.4.0 and the tables of GFM.
A project names the format with `java = "javadoc"` under `[doc-formats]`, and the table of its tags is `[doc-comments.javadoc]`.
Without that entry, a doc comment of Java is a plain comment.

Each part of the syntax is `Prose`, `Masked` or `Dropped`, and the tables below list the parts.
The rest of the syntax is `Dropped`, and a text that no row names is `Prose`.

## What the reader derives from the source

The license of javac and javadoc forbids reading their source, so the reader ports no part of them.
Where the spec names no grammar, the runs of javadoc 25.0.5.1 on small inputs determine the rule, and the tests contain those inputs.
Where the spec and javadoc 25.0.5.1 differ, the reader follows the spec, and a comment of the code says so.
html5gum 0.9.2 tokenizes the HTML as the HTML Standard does ([tokenization]).

## Which comments are doc comments

- `/**` and `/***` start a traditional comment, and `/**/` and `/*!` are plain comments ([spec][spec: traditional-documentation-comments], [JLS 3.7]).
- A run of lines that each start with blanks and `///` is a Markdown comment ([spec][spec: markdown-documentation-comments]).
  A line of four slashes or more is such a line too, and its text follows the first three: `//// text` has the text `/ text`.
- A marker after code on its line starts a doc comment, and a `///` after code joins the `///` lines under it.
  javadoc 25.0.5.1 assigns both to the declaration after them.
- The spec recognizes one doc comment before each declaration ([spec][spec: documentation-comments]).
  The extraction of Tersely does not recognize declarations, so the reader reads every doc comment.
- A `.md` file in `doc-files` is a Markdown file for the document reader, which recognizes no Javadoc tag.
  `package.html` and the HTML files of `doc-files` produce no text.

## The text of a comment

A traditional comment loses `/**`, `*/` and, on each line, the blanks and the first run of stars ([spec][spec: leading-asterisks]).
The run of stars before `*/` is removed too, as in `/** First line ***/`, which javadoc 25.0.5.1 drops.
A line without a star retains its blanks.

A Markdown comment loses the blanks and `///` of each line, and then the indent that its lines share ([spec][spec: markdown-content]).
A line of blanks counts for no indent and loses all its blanks.
The trailing blanks remain, because two of them end a line in Markdown.

The comment is the main description and one part for each block tag, and each part is a separate text ([spec][spec: block-tags]).
So a link definition of Markdown applies only in its part ([spec][spec: inline-tags-and-block-tags]).

## Names of tags

The spec names a tag `@identifier` and specifies no character, so javadoc 25.0.5.1 determines the characters.
A name starts with a character of `Character.isUnicodeIdentifierStart(char)` of Java 25.
It continues with those of `Character.isUnicodeIdentifierPart(char)` and `.`, `-` and `:`.
A name contains no `$`, so `@a$b four` is the tag `a` and the text `$b four`.

## Block tags

A block tag starts at an `@` and a name that open a line after the margin and the blanks ([spec][spec: block-tags]).
It runs to the next block tag.

- An `@` inside a line, as in `a@b.com`, starts no tag, and neither does an `@` with no name after it.
- A line inside an inline tag starts no block tag, also inside one that never closes ([spec][spec: inline-tags]).
- In a traditional comment, a line inside `<pre>` starts a block tag too, because the spec allows each line to start one.
  A line inside a closed HTML comment starts none.
- In a Markdown comment, a line inside a code block or a code span starts no tag ([JEP 467]).
  An HTML comment hides no tag there.

A content that starts on the next line retains its indent.

- An identifier starts with a letter, `_` or `$` and continues with letters, digits, `_` and `$`.
  A qualified name is identifiers that `.` joins, and the type of `@serialField` is the next word that starts as an identifier.
- The value is the longest name at its place, and the text after it is the description.
  A content that opens with no name has no value, as in `@throws {@code Foo} if it fails`, where `{@code Foo}` remains `Masked`.
- The reference of `@see` is the first word, which ends at the first blank outside parentheses ([spec][spec: references]).
  The URL of `@spec` ends at the first blank, because a URL contains none.
  The reader does not check their shape.

## Inline tags

An inline tag opens at `{@` and a name, and it closes at the brace that balances its opening brace ([spec][spec: inline-tags]).
No tag opens in a code span or a code block of a Markdown comment, or in a closed HTML comment of a traditional comment.
Quotation marks and backslashes do not hide a brace, except the quotation marks in the attributes of `{@snippet}`.
In the content of a tag that contains HTML or Markdown, such as `{@summary}`, a closed HTML comment and a code span hide a brace.
In `{@code}` and the other tags whose content is text, they do not.
The name is case sensitive.

"As text" means that the reader reads no HTML, character reference, escape or nested tag there.
Each line of `Prose` loses its leading blanks.
Each line feed is a `Break(Soft)`.
`Masked` text retains its blanks.

- The label of `{@link}` and `{@linkplain}`, the description of `{@index}`, `{@summary}` and `{@return}` contain HTML or Markdown and nested tags.
  In a Markdown comment each is a separate text, with its own link definitions ([spec][spec: inline-tags-and-block-tags]).
  Its blocks join the block of the tag with a `Break(Soft)`.
  The alt text of an image in it is a separate block.
- The description of `{@index}` is a separate block after the block of the tag.
- A `{@link}` with no reference is all `Dropped`.
- The prose of a tag inside `<code>`, `<kbd>` or `<samp>` is `Masked`, and a tag inside an element that produces no block produces no block.
- A tag inside an HTML attribute value, such as `<a href="{@docRoot}/x">`, is `Dropped` with its HTML tag.
  The alt text of `<img>` is the exception, and the reader reads its tags as in any text.
- A `{@` with no name after it, such as `{@ x}`, is `Prose`, and so is a stray `}`.
- A `{@name` that no brace closes before the end of the comment is `Dropped`.
  The rest of the comment is `Prose`, as text.
  Tersely reports `malformed-doc-comment` at the `{@` ([Nesting and broken tags](#nesting-and-broken-tags)).

### Snippets

- The attributes run from the name to the first colon outside quotation marks, or to the closing brace when there is none ([spec][spec: inline-snippets]).
  A quoted text, in single or double quotation marks, can contain a colon and a line feed.
  The reader does not check the attributes.
- The body runs from the line after the colon to the closing brace.
- A tag with no colon has no body.

### Escape sequences

They apply in a traditional comment only ([spec][spec: escape-sequences]).
In `{@code}`, `{@literal}`, `{@snippet}` or an unknown inline tag, they remain as written, in the kind of the tag.

## HTML of a traditional comment

The spec asks for HTML 5 ([spec][spec: html-content]), and html5gum tokenizes it as the HTML Standard does:

- `x<y z>`, `<foo-bar>` and `<K, V>` are tags.
- A tag with no `>` runs to the end of the part, and its text produces no prose.
- `<?`, `<!x`, `</ x`, `<![CDATA[` and a `<!--` with no `-->` open comments, which produce no text.
- A `<` before a character that is not an ASCII letter, as in `<é>` and `a < b`, is text.

The reader decodes no character reference in HTML, because javadoc 25.0.5.1 decodes none.
So `&amp;` remains as written.

- An element of a block, such as `<p>`, `<div>`, `<li>` or `<hr>`, ends the block at its start and at its end.
- A text has the scope of its place: the innermost heading of the open elements, else the outermost list item or block quote, else `Paragraph`.
  So a paragraph inside `<li>` is a `ListItem`.
- A table produces no prose, by the [rules of every reader](../README.md#tables).
- `<pre>` produces no block, unlike in the [HTML](../README.md#html) of every other format.
- An HTML element that is open at a block tag remains open in its own part only.

The elements of a block are these, the flow elements of the HTML standard that a browser displays as blocks ([flow content]):

```text
address article aside blockquote body caption center col colgroup dd details dialog dir div dl dt fieldset figcaption figure footer form h1 h2 h3 h4 h5 h6 head header hgroup hr html legend li main menu nav ol optgroup option p pre search section summary table tbody td tfoot th thead title tr ul
```

## Markdown comments

A Markdown comment is CommonMark with the tables of GFM, the tags of Javadoc and the links to program elements ([spec][spec: markdown-content]).
The reader parses it with `comrak` 1.4.0, and its parts become what the [shared rules](../README.md#markdown) specify.

- A label of a link with no definition that has no shape of a reference, such as `[the docs]`, is `Prose` with its brackets.
- The reader treats an HTML block as the HTML of a traditional comment, `<pre>` included, and decodes no character reference in it.

### The shape of a reference

The section "References" of the spec states the form `module/package.class#member` and no grammar ([spec][spec: references]).
So the runs of javadoc 25.0.5.1 on labels determine the shape.
The reader tests the label as written, before the unescaping of CommonMark.
In this ABNF, `/` is a choice, and a label has at least one part:

```text
label    = [ module "/" ] [ type ] [ "#" ident [ "(" params ")" ] / "##" fragment ]
module   = ident *( "." ident )
type     = "void" / ( primitive / ident [ targs ] ) *( "." ident [ targs ] ) *( "\[" "\]" )
ident    = a Java identifier that is not a keyword, a literal or "_"
targs    = "<" targ *( "," targ ) ">"
targ     = type / "?" [ ( "extends" / "super" ) type ]
params   = [ param *( "," param ) ]
param    = type [ "..." ] [ ident ]
fragment = any characters, but no blank, no "/", and no "(" except one group "(" ... ")" at the end
```

- An identifier has the characters of `Character.isJavaIdentifierStart(int)` and `isJavaIdentifierPart(int)` of Java 25.
- A type of one identifier is none of `var`, `yield`, `record`, `sealed` and `permits`.
- Blanks occur only between the tokens of a parameter list, as the spec says.

## Markdown in a traditional comment

A `/** */` comment is HTML, so its Markdown is text.
`javadoc-markdown-in-html` reports only a code span and a fence, because HTML text rarely contains them for another reason.
Other Markdown can mean other text in HTML, so the rule ignores it.
Examples are `**` in a glob pattern and `[i]` after the name of an array.

## Nesting and broken tags

Inline tags nest at most 100 levels.
The block quotes and the lists of Markdown and the HTML elements `blockquote`, `ul`, `ol` and `dl` count together toward a limit of 100 levels.
They count separately in each part and in the content of each inline tag.
A comment of more than 100 levels produces no block, and Tersely reports `nesting-depth` at the opener of level 101 ([rule](../../../../docs/rules/nesting-depth.md)).
Tersely reports `malformed-doc-comment` for an inline tag that never closes, because the reader cannot determine where the prose after it ends.

## What each part becomes

In a traditional comment, a text of `Prose` contains HTML, and in a Markdown comment it contains Markdown.
The scope `Paragraph`, `Heading(level)`, `ListItem` or `BlockQuote` is that of the HTML or the Markdown around the text.

### Block tags

<!-- tersely-off[table]: each row pairs a part of the format with its kind and source. -->
| Part | Becomes | Scope | Source |
|---|---|---|---|
| The `@` and the name of a block tag | `Dropped` | | [spec: block-tags] |
| The blanks between the name or the value and the content | `Dropped` | | [spec: block-tags] |
| The value of `@param`: an identifier, or `<` an identifier `>` | `Dropped` | | [`param`] |
| The value of `@throws`, `@exception`, `@provides` and `@uses`: a qualified name | `Dropped` | | [`throws`] |
| The value of `@serialField`: an identifier, then a type | `Dropped` | | [`serialField`] |
| The content of `@serial` that is the word `include` or `exclude` alone | `Dropped` | | [`serial`] |
| The content of `@author`, `@since` and `@version` | `Dropped` | | [`since`] |
| The first quote of `@see "string"`, and the last one at its end | `Dropped` | | [`see`] |
| The reference of `@see reference label` | `Dropped` | | [`see`], [spec: references] |
| The URL of `@spec URL title` | `Dropped` | | [`spec`] |
| The content after the value of `@param`, `@throws`, `@exception`, `@provides`, `@uses` and `@serialField` | `Prose` | `Paragraph`, `Heading(level)`, `ListItem` or `BlockQuote` | [`param`], [`throws`], [`serialField`] |
| Any other content of `@serial`, and the content of `@return`, `@deprecated`, `@serialData` and `@hidden` | `Prose` | `Paragraph`, `Heading(level)`, `ListItem` or `BlockQuote` | [`serial`], [`hidden`] |
| The string of `@see "string"` | `Prose` | `Paragraph`, `Heading(level)`, `ListItem` or `BlockQuote` | [`see`] |
| The content of `@see <a href="url">label</a>` | `Prose` | `Paragraph`, `Heading(level)`, `ListItem` or `BlockQuote` | [`see`] |
| The label of `@see reference label` | `Prose` | `Paragraph`, `Heading(level)`, `ListItem` or `BlockQuote` | [`see`] |
| The title of `@spec URL title` | `Prose` | `Paragraph`, `Heading(level)`, `ListItem` or `BlockQuote` | [`spec`] |
| The content of any other name | `Prose` | `Paragraph`, `Heading(level)`, `ListItem` or `BlockQuote` | [Places of prose](../README.md#places-of-prose) |

<!-- tersely-on -->

### Inline tags

<!-- tersely-off[table]: each row pairs a part of the format with its kind and source. -->
| Part | Becomes | Scope | Source |
|---|---|---|---|
| The `{@`, the name, the blanks after the name and the closing brace of an inline tag | `Dropped` | | [spec: inline-tags] |
| The content of `{@code text}`, as text | `Masked` | | [`{@code text}`] |
| The content of `{@literal text}`, as text | `Prose` | Inherited | [`{@literal text}`] |
| The reference of `{@link reference}` and `{@linkplain reference}` | `Masked` | | [`{@link reference}`] |
| The reference of `{@link reference label}` and `{@linkplain reference label}` | `Dropped` | | [`{@link reference}`] |
| The label of `{@link reference label}` and `{@linkplain reference label}` | `Prose` | Inherited | [`{@link reference}`] |
| The arguments of `{@value reference}` and `{@value format reference}`, and the name `value` of `{@value}` | `Masked` | | [`{@value}`] |
| The name of `{@systemProperty name}` | `Masked` | | [`{@systemProperty name}`] |
| The word of `{@index word}`, and the phrase of `{@index "phrase"}` without its quotes | `Prose` | Inherited | [`{@index word}`] |
| The description after that word or phrase | `Prose` | `Paragraph` | [`{@index word}`] |
| The quote and the first word of `{@index "two words}`, with no closing quote | `Prose` | Inherited | [`{@index word}`] |
| The rest of that tag, as a description | `Prose` | `Paragraph` | [`{@index word}`] |
| The text of `{@summary text}` and `{@return text}` | `Prose` | Inherited | [`{@summary text}`], [`{@return text}`] |
| `{@inheritDoc}` and `{@docRoot}` | `Dropped` | | [`{@inheritDoc}`] |
| The attributes of `{@snippet}` and the colon after them | `Dropped` | | [spec: inline-snippets] |
| The text after that colon on its line, as text | `Prose` | Inherited | [`{@snippet}`], [Places of prose](../README.md#places-of-prose) |
| The line feed that ends the line of that colon | `Dropped` | | [spec: inline-snippets] |
| The body of `{@snippet}` | `Masked` | | [spec: inline-snippets] |
| A `{@snippet}` with no colon | `Dropped` | | [spec: inline-snippets] |
| The content of an inline tag with an unknown name, as text | `Prose` | Inherited | [spec: inline-tags], [Places of prose](../README.md#places-of-prose) |

<!-- tersely-on -->

### Escape sequences

<!-- tersely-off[table]: each row pairs a part of the format with its kind and source. -->
| Part | Becomes | Scope | Source |
|---|---|---|---|
| The first `@` of `@@` and of `@*` at the start of a line after the margin | `Dropped` | | [spec: escape-sequences] |
| The character after that `@` | `Prose` | Inherited | [spec: escape-sequences] |
| The first `@` of `@@` right after `{`, where no tag opens | `Dropped` | | [spec: escape-sequences] |
| The `{`, the second `@` and the rest after them | `Prose` | Inherited | [spec: escape-sequences] |
| The `@` of `*@/` | `Dropped` | | [spec: escape-sequences] |
| The `*` and the `/` of `*@/` | `Prose` | Inherited | [spec: escape-sequences] |
| `@@`, `@*` and `@/` elsewhere | `Prose` | Inherited | [spec: escape-sequences] |

<!-- tersely-on -->

### HTML of a traditional comment

<!-- tersely-off[table]: each row pairs a part of the format with its kind and source. -->
| Part | Becomes | Scope | Source |
|---|---|---|---|
| Text between tags, outside every heading, list item and quote | `Prose` | `Paragraph` | [Text] |
| Text inside `<h1>` to `<h6>` | `Prose` | `Heading(level)` | [`<h1>` to `<h6>`] |
| Text inside `<li>` | `Prose` | `ListItem` | [`<li>`] |
| Text inside `<blockquote>` | `Prose` | `BlockQuote` | [`<blockquote>`] |
| `<br>` | `Break(Hard)` | | [`<br>`] |
| The alt text of `<img>` | `Prose` | `AltText` | [alt text] |
| The text of `<code>`, `<kbd>` and `<samp>` | `Masked` | | [`<code>`] |
| A tag with its attributes, and a comment | `Dropped` | | [tokenization] |
| `<script>`, `<style>`, `<table>` and `<pre>` | No block | | [Tables](../README.md#tables), [HTML](../README.md#html) |

<!-- tersely-on -->

### Markdown comments

<!-- tersely-off[table]: each row pairs a part of the format with its kind and source. -->
| Part | Becomes | Scope | Source |
|---|---|---|---|
| The label of a link with no definition that has the shape of a reference | `Masked` | | [spec: links] |

<!-- tersely-on -->

## Patches

The reader adds these to the shared layers of Markdown and HTML:

- An inline tag is one placeholder in the text that `comrak` or the HTML grammar reads.
  `fill_placeholders` returns the parts of the inline tag ([Inline tags](#inline-tags)).
- The scanner of the reader consumes each HTML comment of a traditional comment, so the shared HTML grammar receives none ([Inline tags](#inline-tags)).
- The element set `HTML` of the reader hides `<pre>`, which the shared rules read as prose ([HTML of a traditional comment](#html-of-a-traditional-comment)).
- In a Markdown comment, a label with no definition that has the shape of a reference is a name ([The shape of a reference](#the-shape-of-a-reference)).
  `reference::is_reference` is the `names` of `MARKDOWN`.

## Quirks

- The reader tokenizes the HTML of a traditional comment as the HTML Standard does ([spec][spec: html-content]).
  javadoc 25.0.5.1 reads a `<` that opens no complete tag as text.
- A reference ends at the first blank outside parentheses, because the spec allows blanks only in a parameter list ([spec][spec: references]).
  So `{@link Map<K, V> label}` has the reference `Map<K,` and the label `V> label`, where javadoc 25.0.5.1 treats `Map<K, V>` as the reference.
- In a Markdown comment, javadoc 25.0.5.1 also reads `[Map<K, V>]` and `[Foo <T>]` as references, and they are `Prose` with their brackets here.
- The spec says that tables use the syntax of GFM, where a table can follow a line of a paragraph and produces no prose.
  javadoc 25.0.5.1 reads Markdown with commonmark-java 0.22.0, which starts a table only at the start of a paragraph.
  The reader follows the spec.

## Settings of a project

- `java = "javadoc"` under `[doc-formats]` enables the format for the `/** */` and the `///` comments of Java.
- `[doc-comments.javadoc]` names the tags that the project adds, as the `-tag` options and the taglets of a build do.
  The reader does not read the build.
  - `prose-tags` names a tag whose content is prose.
  - `code-tags` names a tag whose content is code, such as `{@jls 3.7}`.
  - `ignore-tags` names a tag whose content is not prose, such as `@category`.
- A name applies to a block tag and to an inline tag alike.
  The content of a block tag extends to the next block tag.
- The name of a tag contains letters, digits, `_`, `.`, `-` and `:`, and its case counts.
  The `@` before it is optional.
  A tag of the standard doclet, such as `param`, is an error of the configuration.
- [Tags of a project](../../../../docs/formats/index.md#tags-of-a-project) describes a name in two lists, and a label such as `Takes:`.
- In a `/** */` comment, write code in `{@code ...}`, `<code>` or `<pre>`.
  - Markdown is text there, and `javadoc-markdown-in-html` reports a code span and a fence.
  - An indent marks no code there.
  - The `<K, V>` of `Map<K, V>` is an HTML tag, so write `{@code Map<K, V>}`.
- In a `///` comment, write code in a code span, in a fence, or in an indented block.
- No rule reads the text of `@since`, `@author` and `@version`.

[spec: traditional-documentation-comments]: https://docs.oracle.com/en/java/javase/27/docs/specs/javadoc/doc-comment-spec.html#traditional-documentation-comments
[JLS 3.7]: https://docs.oracle.com/javase/specs/jls/se27/html/jls-3.html#jls-3.7
[spec: markdown-documentation-comments]: https://docs.oracle.com/en/java/javase/27/docs/specs/javadoc/doc-comment-spec.html#markdown-documentation-comments
[spec: documentation-comments]: https://docs.oracle.com/en/java/javase/27/docs/specs/javadoc/doc-comment-spec.html#documentation-comments
[spec: leading-asterisks]: https://docs.oracle.com/en/java/javase/27/docs/specs/javadoc/doc-comment-spec.html#leading-asterisks
[spec: markdown-content]: https://docs.oracle.com/en/java/javase/27/docs/specs/javadoc/doc-comment-spec.html#markdown-content
[spec: block-tags]: https://docs.oracle.com/en/java/javase/27/docs/specs/javadoc/doc-comment-spec.html#block-tags
[spec: inline-tags-and-block-tags]: https://docs.oracle.com/en/java/javase/27/docs/specs/javadoc/doc-comment-spec.html#inline-tags-and-block-tags
[spec: inline-tags]: https://docs.oracle.com/en/java/javase/27/docs/specs/javadoc/doc-comment-spec.html#inline-tags
[JEP 467]: https://openjdk.org/jeps/467#JavaDoc-tags
[`param`]: https://docs.oracle.com/en/java/javase/27/docs/specs/javadoc/doc-comment-spec.html#param
[`throws`]: https://docs.oracle.com/en/java/javase/27/docs/specs/javadoc/doc-comment-spec.html#throws
[`serialField`]: https://docs.oracle.com/en/java/javase/27/docs/specs/javadoc/doc-comment-spec.html#serialfield
[`serial`]: https://docs.oracle.com/en/java/javase/27/docs/specs/javadoc/doc-comment-spec.html#serial
[`see`]: https://docs.oracle.com/en/java/javase/27/docs/specs/javadoc/doc-comment-spec.html#see
[`spec`]: https://docs.oracle.com/en/java/javase/27/docs/specs/javadoc/doc-comment-spec.html#spec
[`hidden`]: https://docs.oracle.com/en/java/javase/27/docs/specs/javadoc/doc-comment-spec.html#hidden
[`since`]: https://docs.oracle.com/en/java/javase/27/docs/specs/javadoc/doc-comment-spec.html#since
[spec: references]: https://docs.oracle.com/en/java/javase/27/docs/specs/javadoc/doc-comment-spec.html#references
[`{@code text}`]: https://docs.oracle.com/en/java/javase/27/docs/specs/javadoc/doc-comment-spec.html#code
[`{@literal text}`]: https://docs.oracle.com/en/java/javase/27/docs/specs/javadoc/doc-comment-spec.html#literal
[`{@link reference}`]: https://docs.oracle.com/en/java/javase/27/docs/specs/javadoc/doc-comment-spec.html#link
[`{@value}`]: https://docs.oracle.com/en/java/javase/27/docs/specs/javadoc/doc-comment-spec.html#value
[`{@systemProperty name}`]: https://docs.oracle.com/en/java/javase/27/docs/specs/javadoc/doc-comment-spec.html#systemproperty
[`{@index word}`]: https://docs.oracle.com/en/java/javase/27/docs/specs/javadoc/doc-comment-spec.html#index
[`{@summary text}`]: https://docs.oracle.com/en/java/javase/27/docs/specs/javadoc/doc-comment-spec.html#summary
[`{@return text}`]: https://docs.oracle.com/en/java/javase/27/docs/specs/javadoc/doc-comment-spec.html#return
[`{@inheritDoc}`]: https://docs.oracle.com/en/java/javase/27/docs/specs/javadoc/doc-comment-spec.html#inheritdoc
[`{@snippet}`]: https://docs.oracle.com/en/java/javase/27/docs/specs/javadoc/doc-comment-spec.html#snippet
[spec: inline-snippets]: https://docs.oracle.com/en/java/javase/27/docs/specs/javadoc/doc-comment-spec.html#inline-snippets
[spec: escape-sequences]: https://docs.oracle.com/en/java/javase/27/docs/specs/javadoc/doc-comment-spec.html#escape-sequences
[spec: html-content]: https://docs.oracle.com/en/java/javase/27/docs/specs/javadoc/doc-comment-spec.html#html-content
[tokenization]: https://html.spec.whatwg.org/multipage/parsing.html#tokenization
[Text]: https://html.spec.whatwg.org/multipage/syntax.html#syntax-text
[`<h1>` to `<h6>`]: https://html.spec.whatwg.org/multipage/sections.html#the-h1,-h2,-h3,-h4,-h5,-and-h6-elements
[`<li>`]: https://html.spec.whatwg.org/multipage/grouping-content.html#the-li-element
[`<blockquote>`]: https://html.spec.whatwg.org/multipage/grouping-content.html#the-blockquote-element
[`<br>`]: https://html.spec.whatwg.org/multipage/text-level-semantics.html#the-br-element
[alt text]: https://html.spec.whatwg.org/multipage/embedded-content.html#attr-img-alt
[`<code>`]: https://html.spec.whatwg.org/multipage/text-level-semantics.html#the-code-element
[flow content]: https://html.spec.whatwg.org/multipage/rendering.html#flow-content-3
[spec: links]: https://docs.oracle.com/en/java/javase/27/docs/specs/javadoc/doc-comment-spec.html#links
