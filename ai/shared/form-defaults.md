The tersely defaults:
- Full sentences, each with a verb and a stop at its end, also after a colon and at the end of a line of code.
  A stop after a phrase does not make a sentence.
- The summary of a declaration, the first sentence of a doc comment and a file header are full sentences too.
  Only the summary of a function can omit its subject and start with its verb, such as `Returns the row of the key.`.
  The text of a tag, such as the description of a parameter, can be a noun phrase.
- A heading of Markdown names a section, so it can be a phrase without a stop, also inside a doc comment.
  An example is `# Examples` in a doc comment of Rust.
  A cell of a table can be a phrase too.
- Write a phrase as the full sentence that it means, and add no claim.
  For example, `// A small instance for testing.` becomes `// The tests use this small instance.`.
- A list after a sentence that ends with a colon continues that sentence, so its items can be phrases without a stop.
  All items of one list end in the same way.
- A list ends at a blank comment line, and without one the next line continues the last item.
- Never put prose in aligned columns, such as a table of names and their reasons, or in an indented list.
  `Aligned` reports such text, because no other rule reads it.
  Write a list without an indent instead.
  An item can name its subject, and a nested list below it holds the full sentences about that subject.
  For example:

  ```
  # These checks are off everywhere:
  # - `modernize-use-trailing-return-type`
  #   - It is only for style.
  #   - The code convention is Google style.
  ```

  Put code in a fence of three backticks, or after a `$ ` prompt for a command, because an indent marks no code.
  In a doc comment, its doc tool decides what is code, such as a block after `::` in a Python docstring.
  Keep a table only if its rows and columns are data, such as the output of a program, and not prose.
  Put it between `tersely: off[Aligned] <why the text must be a table>` and `tersely: on`.
- One fact per sentence, condition before statement, at most 25 words per sentence, and no two sentences on one line.
- An exception of another linter, such as `// NOLINTNEXTLINE(check)`, takes its reason from its own line or from a comment right above it.
  That comment is a plain comment on a line of its own, and not a doc comment or another directive.
  If the line of the exception is too long, move its reason to such a comment.
  The reason of a `tersely:` directive stays on the line of the directive.
- Active voice where the old text or the code names the actor and the actor matters.
  If neither names the actor, if the actor does not matter, or if the object matters more than the actor, a passive is correct.
- Allowed modal verbs only (`can`, `will`, `must`).
- American spelling, no contractions, no semicolons, no em dashes, no idiomatic phrasal verbs.
- English in ASCII.
  Backticks can hold a character outside ASCII.
- A name of code goes in backticks.
