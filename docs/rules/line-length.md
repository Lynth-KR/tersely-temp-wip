<!-- `UPDATE_GENERATED=1 cargo test --lib rules::page` writes this page from the code of the rule. Do not edit it. -->

# `line-length`

A line that is longer than `line-length` in a comment, or than `document-line-length` in a document.

The default severity is `error`.
The rule checks comments and documents.
The rule has no fix.

## What it reports

The rule reports a line of a comment that is longer than `line-length`, 120 columns by default.
It reports a line of a document only if `document-line-length` sets a width.

These lines are no findings:

- A line that a line break cannot shorten, such as a line with a long URL
- A line whose code reaches the limit before its comment starts
- Code in a comment, such as a line in a fence or after a prompt
- A directive of Tersely on a line of its own
- A heading, a table or code of a document

## Why

If `line-length` is the width of the code formatter, the comments and the code have the same width.

## Examples

The rule reports this text:

```python
# abcd abcd abcd abcd abcd abcd abcd abcd abcd abcd abcd abcd abcd abcd abcd abcd abcd abcd abcd abcd abcd abcd abcd abcd abcd.
```

The rule does not report this text:

```python
# Abcd abcd abcd abcd abcd abcd abcd abcd abcd abcd abcd abcd abcd abcd abcd abcd abcd abcd abcd abcd abcd abcd abcd
# abcd abcd.
```

## Resolve a finding

- Break the line at a word before the limit.
- Move a comment after code to a line of its own above the code.
