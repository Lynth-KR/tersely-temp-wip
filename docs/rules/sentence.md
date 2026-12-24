<!-- `UPDATE_GENERATED=1 cargo test --lib rules::page` writes this page from the code of the rule. Do not edit it. -->

# `sentence`

Comment text without a stop at its end, or a list whose items end in two ways.

The default severity is `error`.
The rule checks comments and documents.
The rule has no fix.

## What it reports

The rule reports a paragraph or a list item without a stop (`.`, `?`, `!` or `:`) at its end.
It also reads a comment after code.
An annotation such as `TODO:`, `TODO(name):` or `FIXME:` starts a paragraph, and the text after it needs a stop.

A list after a sentence that ends with a colon continues that sentence, even across a blank line.
Its items need no stop, but they must all end in the same way.
The rule compares only whether an item ends with a stop.
So `- a,` and `- b.` end in two ways, and `- a,` and `- b` do not.

A heading, a table and a text that ends with a URL need no stop.

## Why

A full sentence states a claim that a reader can check against the code, and a phrase states none.
So Tersely requires one form for every comment, also for a short comment at the end of a line of code.

Other linters and style guides allow a phrase there, such as `# Compensate for border` in PEP 8.
If a project does not want one form in every comment, Tersely does not suit the project.

## Examples

The rule reports this text:

```python
x = 1  # the count
```

The rule does not report this text:

```python
x = 1  # The count of rows starts at one.
```

## Resolve a finding

- Write a full sentence with a verb, and end it with a stop.
- Delete a comment that only repeats the code.
- Mark code as code, such as with a fence.
- End every item of a list with a period, or none.
