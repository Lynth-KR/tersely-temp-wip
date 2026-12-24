<!-- `UPDATE_GENERATED=1 cargo test --lib rules::page` writes this page from the code of the rule. Do not edit it. -->

# `aligned`

A table in a plain comment, which no rule of prose reads.

The default severity is `error`.
The rule checks only comments.
The rule has no fix.

## What it reports

The rule reports two or more rows of a plain comment whose blanks align in a column of two spaces or more.
It also reports a table of Markdown in a plain comment.
The rule `table` reports a table in a document, or in a doc comment whose format `[doc-formats]` names.

These texts form no column:

- The text after a list marker
- A match of `block-ignores` or `token-ignores`

## Why

No rule of prose reads a table, so prose in it escapes every rule of prose.

## Examples

The rule reports this text:

```python
# The arms:
#   plain   the maps of the example
#   flat    one array
x = 1
```

The rule does not report this text:

```python
# The arms:
# - `plain` retains the maps of the example.
# - `flat` retains one array.
x = 1
```

## Resolve a finding

- Write prose as sentences or as a list.
- Put code in a fence.
- Put a table of data between `tersely-off[aligned]: <why it must be a table>` and `tersely-on`.
- Put prose that is no table between `tersely-not[aligned]: <why it is prose>` and `tersely-on`, and every rule reads it.
