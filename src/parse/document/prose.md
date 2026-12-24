# Markdown files

The reader reads a whole file of the kind `.md` or `.markdown`, and no part of it is a comment.
A `.md` file in a folder whose name ends in `.docc` is an article of DocC, and the [reader of DocC](../doc_comments/docc/README.md) reads it.
The Markdown reader reads a file with `comrak` 1.4.0, a port of `cmark-gfm`, as CommonMark 0.31.2.
The rule of the comment readers about [rendering](../doc_comments/README.md#rendering) applies to Markdown files too.
The Markdown reader accepts these extensions of the GFM spec: tables (4.10), task list items (5.3), strikethrough (6.5) and autolinks (6.9).
It also reads the alerts of GitHub, such as `> [!NOTE]`.
The marker of an alert is not prose, except where its brackets contain the text of a link, such as in `[!NOTE](url)`.
The text after the marker on its line is prose.
GitHub supports front matter and math in dollars, and no spec describes them, so Tersely defines the rules for them.
Footnotes are no part of GFM either, and GitHub defines them in "Basic writing and formatting syntax", section Footnotes.
A footnote reference and the marker of a definition are `Dropped`, and the text of a definition is prose.
The blocks of a definition remain at the place where the author wrote it, also when nothing refers to it.
Front matter is YAML or TOML at the start of the file.
YAML starts with a `---` line and ends with a `---` or `...` line.
TOML is between `+++` lines.
A string in it is prose.
Such a string is the value of a field at any depth, an item of a list, or the text of a block scalar.
A quoted string or a plain string can span several lines.
In TOML, a string in quotation marks or in triple quotation marks is prose.
A key, an anchor, a tag, a comment, a value that is no string and a flow value (`[ ... ]` or `{ ... }`) are not prose.

The parts of Markdown become what the [shared rules](../doc_comments/README.md#markdown) say.
The reader decodes a character reference in raw HTML.
An HTML comment such as `<!-- tersely-off: -->` contains a directive of Tersely.
A file of more than 100 [levels](../doc_comments/README.md#nesting) produces no block, and Tersely reports `nesting-depth`.

The patterns of `block-ignores` match the whole file, and the patterns of `token-ignores` match within each line.
Each match of `block-ignores` becomes blanks of its byte length before GFM reads the file.
The reader removes the blanks at the start of a line before GFM reads the line, in the same way as it removes a label.
Each match of `token-ignores` becomes a word of its byte length, and Tersely masks the word as code after GFM reads the file.
A match of `token-ignores` that only blanks follow on its line becomes blanks instead.

A label of the project, such as `Guide:`, opens a line after its blanks, and the reader removes it before GFM reads the file.
A line tag covers its whole line, so the line is blank.
A paragraph tag covers only its label, and its text stays in the paragraph of its line.
A tag with `@` or `\` is text.
