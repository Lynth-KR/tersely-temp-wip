# Labeling: what one line of a comment is

## The task

Assign one label to each line that a batch shows.
The labels measure the judgment of the shape of a comment, so they say what a line is, by the definitions below.

- Input: one batch file.
  Under each `### number`, a code block shows a line of a comment, which starts with `>> `.
  It also shows the 4 lines of source before and after it.
- A line `Comment text:` under the block marks a comment that follows code on its line.
  Label the text of `Comment text:`, and not the code before it.
- Output: one file, with one line for each item: `number<TAB>label<TAB>note`.
  Write a note only with `unsure`, and leave it empty otherwise.
- Label every item of the batch, and skip none.

## The labels

A label says what the line is.
It does not say how to fix the line, or how a tool treats it.

<!-- tersely-off[table]: each row contains one value in each column for reference. -->
| Label | The line is |
|---|---|
| `prose` | Natural language that a person reads: a sentence or a part of one. A list item, a line of a license, a short phrase such as a heading, a sentence with names or bits of code in it, and the line that continues the sentence of the line before are prose. So is a sentence in a language other than English. |
| `code` | A line of source code in any language: commented-out code, an example, a shell command, the arguments of a command (`-XX:+UseZGC`), assembly, bytecode, or a piece of a configuration such as JSON. |
| `table` | A row of a table whose columns spaces align. A row whose cells hold sentences is still `table`. So is a key and a value aligned in columns, such as `Name:        foo.h`. |
| `data` | A value that is neither a sentence nor code: a URL alone, a hex dump, a list of paths or of module names, a number, a version. |
| `art` | A drawing or a decoration: a diagram, a tree, a box, arrows, a rule of a box. |
| `unsure` | The context does not settle which of the five the line is. Write in the note, in one sentence, between which labels you cannot decide. |

<!-- tersely-on -->

When a line fits more than one label, decide in this order:

1. A line that is part of a table whose columns spaces align is `table`, also when its cells contain code or sentences.
2. A line that is part of a drawing or a diagram is `art`.
3. A line that is part of a block or an example of code is `code`, also a lone `}` between lines of code.
4. A line that contains a sentence is `prose`.
   Names and bits of code in a sentence do not change that.
5. Any other line is `data`.

These cases arise often:

- A cell of a table that continues on the next line makes that line part of the table, so it is `table`.
  An example is `//              the class above it.` under `// Purpose:     Draws the widget, and wraps`.
- In a doc comment that a doc tool reads (`/** */`, `///`, `//!`), a tag whose text aligns in a column is no table.
  An example is `@param name   text`.
  When the content of such a tag is a sentence, its line is `prose`.
  When such a tag contains only a value, its line is `data` (`@since    1.1`, `@throws X   {@inheritDoc}`).
- In a plain comment (`//`, `/* */`, `#`), a tag whose text aligns in a column is `table`.
  So is a line that continues its cell.
- A line of HTML tags only, such as `<p>`, `</ul>` or `<BR>`, and a line of an inline directive only, such as `{@tool snippet}`, is `data`.
- A comment inside an example of code is part of the example, so it is `code`.
- A short phrase after code, such as `import path` or `missing colon`, is `prose`.

## Rules

- Decide by the `>>` line and the lines around it only.
  Do not guess from the name of a file or of a project.
- Read the batch and write the output, and do nothing else: run no command, and read or write no other file.
  Do not open the output of another labeler.
- When you are not sure, write `unsure` and do not guess.

## At the end

Report the path of the output, the number of items, the number of each label, and the number of `unsure`.
