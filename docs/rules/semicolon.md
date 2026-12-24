<!-- `UPDATE_GENERATED=1 cargo test --lib rules::page` writes this page from the code of the rule. Do not edit it. -->

# `semicolon`

A semicolon.

The default severity is `error`.
The rule checks comments, documents and commit messages.
The rule has no fix.

## What it reports

The rule reports a semicolon in prose.
A semicolon in code is no finding.

## Why

Tersely asks for one fact in each sentence, and a semicolon joins two sentences.
ASD-STE100 (Simplified Technical English), Issue 9, excludes the semicolon too (rule 8.1).

## Examples

The rule reports this text:

```python
# Read the file; then parse it.
```

The rule does not report this text:

```python
# Read the file.
# Then parse it.
```

## Resolve a finding

- Write two full sentences.
- If semicolons separate the items of a list, write a list with one item on each line.
