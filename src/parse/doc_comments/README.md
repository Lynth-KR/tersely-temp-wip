# Rules that every reader follows

The page of each reader describes what the grammar of its format determines.
This page states the rules that apply to every format, and the page of each reader links to it.

## Places of prose

A place of prose is a place that the documentation of the format designates for prose.
A part that the documentation designates for a value, a reference or code is not prose.
Text in a place that no documentation describes is prose, and its author is expected to delete or correct it.
Where the documentation and the code of the official tool disagree, the reader follows the documentation.
A comment in the code of the reader then states what the documentation specifies and what the tool does.
Text in a place of prose is prose even where the tool hides it.
A reader does not read the build settings of a project.

## Masked

The grammar of each format determines what is code: `+foo+` in YARD, `{@code x}` in Javadoc, `\c x` in Doxygen and `` `x` `` in Markdown.
The reader classifies such code as `Masked`, so it remains a word of its sentence.
Code that an author writes as plain text in a place of prose is prose.

Where the parser of a format links bare URLs, its grammar determines which text is a URL and where the URL ends.
The reader masks such a URL.
A form of URL that the grammar does not link, such as `example.com` in GFM, is prose.
Where the parser links no URL, Tersely masks each bare URL that the extended autolinks of GFM recognize.
This rule applies in a format whose parser links no URL.
It also applies in a place where the parser links none, such as the text of a link.
An author who needs a URL to end at a different position encloses the URL in the link syntax of the format.

## Tables

A table produces no block in any format, because nothing in a table indicates which cell contains prose and which contains a value.
`table` reports it.

## Character references

A reader decodes a character reference only where the parser of its tool decodes it.
It decodes numeric references and the names of the standard table of HTML.
A name that only a tool defines, such as one of Doxygen, remains as written.

## HTML

The text of `script` and `style` produces no block.
The text of `code`, `kbd` and `samp` is code, unless the documentation of the format lists other elements of code.
The text of every other element is prose, including the text of `pre` and of an obsolete element such as `xmp`.
The section Patches of the page of a format names each element that its reader treats differently.

## Markdown

A reader of a format whose text is Markdown parses it as CommonMark and GFM.
Its page names its parser and the extensions that the parser recognizes, such as the alerts, the footnotes and the math in dollars of GitHub.
The parts of Markdown become the following, unless the section Patches of the page of a format specifies otherwise:

<!-- tersely-off[table]: each row pairs a part of Markdown with its kind, scope and source. -->
| Part | Becomes | Scope | Source |
|---|---|---|---|
| A paragraph, and the text of a footnote definition | `Prose` | `Paragraph` | |
| A heading | `Prose` | `Heading(level)` | |
| A list item | `Prose` | `ListItem` | |
| A quote and an alert | `Prose` | `BlockQuote` | |
| The text of a link | `Prose` | Inherited | |
| The alt text of an image, and the `alt` of an `<img>` outside an element of code or an element without prose | `Prose` | `AltText` | |
| The character after the `\` of an escape, and a delimiter that matches nothing | `Prose` | Inherited | |
| A character reference in Markdown text | `Prose` | Inherited | [Character references](#character-references) |
| The marks of emphasis, of strikethrough, of a heading, of a list, of a task, of a quote and of an alert, the `\` of an escape, the brackets, the destination and the title of a link or an image, a link definition, a footnote reference and the marker of a footnote definition | `Dropped` | | |
| The backticks of a code span, the dollars of math and the angle brackets of an autolink | `Dropped` | | |
| A soft line break | `Break(Soft)` | | |
| A hard line break | `Break(Hard)` | | |
| The text of a code span, math in dollars, an autolink and a bare URL | `Masked` | | [Masked](#masked) |
| A code block, a thematic break and a table | No block | | [Tables](#tables) |
| The text of HTML, in a block or between the inline marks of Markdown | `Prose` | Inherited | [HTML](#html) |
| A heading of an HTML block | `Prose` | `Heading(level)` | [HTML](#html) |
| A list item of an HTML block | `Prose` | `ListItem` | [HTML](#html) |
| A quote of an HTML block | `Prose` | `BlockQuote` | [HTML](#html) |
| An HTML comment | No block | | |
| The text after the end of an HTML comment on its line | `Prose` | Inherited | |

<!-- tersely-on -->

- The outermost list item or block quote, of Markdown or of HTML, assigns its scope to the paragraphs, list items and block quotes inside it.
- An alt text is a separate block.
- If the parser of a tool recognizes alerts, the marker of an alert is `Dropped`, and otherwise it is `Prose`.
  The text after the marker of an alert on its line is `Prose`.
  If the brackets of the marker contain the text of a link, as in `[!NOTE](url)`, their text is `Prose` too.
- The reader decodes a character reference in Markdown text.
  A character reference in raw HTML receives the kind of the text around it ([Character references](#character-references)).
  It remains as written, unless the page of the format states that the format decodes it.
- Each line of code is recorded in `skips` as code, and each line of a table as a table.
  A reader records a line of code even if the line also contains prose, because `parse.rs` removes that record.
- The tags of HTML are `Dropped`, and `<br>` is a `Break(Hard)`.
- The text of an HTML comment is recorded in `markup` for its line, where a directive can occur.

The content of a tag can be a value alone, such as the version of `@since`.
The reader records each line of such content in `markup` too.
In most formats that content continues to the next tag, so a directive below the tag is a line of the value.

Some formats link a program element from its name in brackets.
In such a format, `[Name]` and `[Name][]` mark the name as `Masked`, and `[text][Name]` marks its text as `Prose` and drops the name.
This applies when `Name` is a name and no link definition has that label.
The page of such a format defines what a name is.
Brackets that contain no name and that Markdown does not parse as a link are `Prose` as written.

## Nesting

A list or a block quote of Markdown counts as one level, and so does an HTML `blockquote`, `ul`, `ol` or `dl`.
Levels of Markdown and of HTML are counted together, also when an HTML element contains a block quote.
A doc comment or a document of more than 100 levels produces no block, and Tersely reports [`nesting-depth`](../../../docs/rules/nesting-depth.md).
The reader does not read the directives of Tersely in such a text either.
In a plain comment, a directive, a tag or a line without prose ends a run of lines.
Each run is a text of its own.
Only a run of more than 100 levels produces no block.
The finding is located at the opener of level 101.
That opener is the `>` of a block quote, the marker of a list, or the `<` of an HTML tag.
The page of a format names what else counts as a level.

## Rendering

A reader follows the parsing of its tool and none of its rendering.
So a link that the tool cannot resolve has the same kind as a link that it resolves.
