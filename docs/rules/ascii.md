<!-- `UPDATE_GENERATED=1 cargo test --lib rules::page` writes this page from the code of the rule. Do not edit it. -->

# `ascii`

A character outside ASCII that is not in code.

The default severity is `error`.
The rule checks comments, documents and commit messages.
The rule has no fix.

## What it reports

The rule reports a character outside ASCII in prose, such as a curly quotation mark or an arrow.
A character in code is no finding, and neither is a character reference such as `&eacute;`, because the source writes it in ASCII.

## Why

Not every tool reads a source file as UTF-8.
For example, the compiler of Microsoft reads a file without a byte-order mark in the code page of the system, unless it receives `/utf-8`.

## Examples

The rule reports this text:

```python
# The café is open.
```

The rule does not report this text:

```python
# The name `café` has an accent.
```

## Resolve a finding

- Write the character in ASCII, such as `->` for an arrow.
- Write its name or its meaning in words.
- If the text is about the character, mark the character as code.
