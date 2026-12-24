<!-- `UPDATE_GENERATED=1 cargo test --lib rules::page` writes this page from the code of the rule. Do not edit it. -->

# `table`

A table in a document or a doc comment, which no rule of prose reads.

The default severity is `error`.
The rule checks comments and documents.
The rule has no fix.

## What it reports

The rule reports a table in a document, or in a doc comment whose format `[doc-formats]` names:

- A table of Markdown or of HTML
- A grid table, a simple table and the directives `table`, `list-table` and `csv-table` of reStructuredText
- A `<list type="table">` of C#
- A table of Zig

The rule `aligned` reports a table in any other comment.

## Why

No documentation says whether a cell contains a sentence or a value.
So no rule of prose reads a table, and prose in it escapes every rule of prose.

## Examples

The rule reports this text:

```markdown
| Name | Use |
|---|---|
| `run` | Runs the job. |
```

The rule does not report this text:

```markdown
- `run` runs the job.
```

## Resolve a finding

- Write the cells as sentences or as a list.
- Put a table of data between `tersely-off[table]: <why it must be a table>` and `tersely-on`.
