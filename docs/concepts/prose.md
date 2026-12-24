# How Tersely reads prose

Tersely decides once which text is prose, and every rule reads that decision.
[Settings of the prose](../configuration/prose.md) describes how a project changes it.

## Comments

In a code file, Tersely reads the comments, and not the code or its strings.
It reads a doc comment or a docstring by its [format](../formats/index.md), and any other comment as [Markdown](#markdown).
The rest of this section is about these plain comments.

### Code in a comment

Put code in a fence of three backticks, or after `>>>` or `$ ` at the start of a line.
An indent marks no code in a comment, although Markdown reads it as code.

### Text that is not prose in a comment

These parts of a comment are not prose:

- A line that contains a table or looks like code, which [`aligned`](../rules/aligned.md) or [`code-like-comment`](../rules/code-like-comment.md) reports.
  A diagram can have that shape too.
- A decoration, such as a line of `=`, which [`banner`](../rules/banner.md) reports.
- A directive of a widely used tool, such as `# noqa: F401`.
  The text after a linter exception is its reason, and [`exception-reason`](../rules/exception-reason.md) asks for one.
- A license marker, such as `SPDX-License-Identifier:`.
- A label after `}`, `#endif` or `#else`, such as `} // namespace app`.

In Go, Tersely also skips a generated file, the C code before `import "C"` and the expected output of an example.

## Markdown

Tersely reads CommonMark with the extensions of GFM, math in dollars, footnotes and front matter.

### Text that is not prose in Markdown

These parts of a text are not prose:

- Code, math such as `$x_1$`, URLs and the address of a link
- A table, which [`table`](../rules/table.md) reports in a document
- An HTML tag, so `Vec<T>` without backticks loses its `<T>`, and [`inline-html`](../rules/inline-html.md) reports it
- The content of `<code>`, `<kbd>`, `<samp>`, `<table>`, `<script>` and `<style>`, and an HTML comment
- The keys of the front matter, and its values in brackets, such as `tags: [a, b]`

These parts are prose:

- The text in double quotation marks, so put an example phrase in backticks
- The alt text of an image, and a string in the front matter, such as `title`
- The text of an HTML block, where Markdown such as `*x*` stays as typed

### Other dialects of Markdown

Tersely reads the markup of another dialect as text, and [`markdown-dialect`](../rules/markdown-dialect.md) reports common markup of this kind, such as an admonition of mkdocs.
To retain it, put it between `tersely-off[markdown-dialect, ambiguous-sentence-boundary]: <why it stays>` and `tersely-on`.
If a blank line follows the first line, name `sentence` in place of `ambiguous-sentence-boundary`.
For many admonitions, `token-ignores = ['^[!?]{3}\+? .*']` skips each first line, but then no rule reads the indented body.

## reStructuredText

Tersely reads a `.rst` file as docutils reads it, and not as Markdown.

## Sentences

A sentence usually ends at a stop before a blank or at the end of a line.
The stop of a common abbreviation ends none, such as `cf.`, `Eq. (3)` or `fig. 2`.
Write another abbreviation in full, such as `Appendix 3` in place of `App. 3`.

The items of a list can be phrases if the sentence right before the list ends with a colon.
