# Settings of the rules

Each of these settings changes what a rule reports.
[Settings of the severity](severity.md) describes how to change the severity of a rule.

## `line-length`

This setting is the number of columns of a full line of a comment.
[`line-length`](../rules/line-length.md) and [`ambiguous-sentence-boundary`](../rules/ambiguous-sentence-boundary.md) use it.

The value is an integer of 1 or more, and the default is `120`.

```toml
line-length = 100
```

## `document-line-length`

This setting is the number of columns of a full line of a Markdown or reStructuredText file.
Set it if the project breaks the lines of its documents at a width.
The rules that use `line-length` use this setting in documents.

The value is an integer of 1 or more, and by default a document has no width.

```toml
document-line-length = 80
```

Without a width, each sentence of a document occupies one line, so a diff shows each changed sentence.
If a project breaks the lines of its documents by hand, set `ambiguous-sentence-boundary` to `suggestion` for them in [`per-file-severity`](severity.md#per-file-severity).

## `fragment-words`

This setting is the largest number of words of a phrase that [`fragment`](../rules/fragment.md) reports.

The value is an integer of 0 or more, and the default is `3`.

```toml
fragment-words = 4
```

## `lowercase-words`

This setting lists the words that can start a sentence in small letters, such as the name of a tool.
[`capital-start`](../rules/capital-start.md) reads the list, and a word matches only in its own case.

The value is a list of strings, and the default is an empty list.

```toml
lowercase-words = ["npm", "iOS"]
```

## `terms`

This setting names the terms of the project, with the other names that the project does not want.
[`terms`](../rules/terms.md) reports each other name, and its message names the term.

The value is a table from a term to a list of other names of the same thing, and the default is an empty table.
A name can be in one place only: as a term, or as another name of one term.

```toml
[terms]
row = ["record", "entry"]
"time slot" = ["period"]
```

### Which text matches

The rule matches whole words and ignores case.
List each form that the project does not want, such as a plural.
A name of several words also matches where a line break inside a sentence splits it.

A name that overlaps its term in the text is not a finding, because the text writes the term there.
For example, with `"block quote" = ["quote or list"]`, `block quote or list` is not a finding, and `quote or list` alone is one.
The rule also recognizes the term with `s` or `es` after it, but no other form, such as `entries` for `entry`.

A name that contains the whole term is still a finding, such as `auto-fix` for the term `fix`.
