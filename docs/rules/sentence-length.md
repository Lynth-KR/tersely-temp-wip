<!-- `UPDATE_GENERATED=1 cargo test --lib rules::page` writes this page from the code of the rule. Do not edit it. -->

# `sentence-length`

A sentence of more than 25 words.

The default severity is `error`.
The rule checks comments, documents and commit messages.
The rule has no fix.

## What it reports

The rule reports a sentence of more than 25 words.
It reads a paragraph, a list item and a block quote, and not a heading.

## Why

A long sentence usually states several facts, and a reader must remember all of them until its end.
ASD-STE100 (Simplified Technical English) has the same limit for descriptive text.

## Examples

The rule reports this text:

```python
# word word word word word word word word word word word word word word word word word word word word word word word word word word.
```

The rule does not report this text:

```python
# The parser reads the header.
# Then it reads each table.
```

## Resolve a finding

- Split the sentence into full sentences, each with a verb and one fact.
- Delete the words that add nothing.
