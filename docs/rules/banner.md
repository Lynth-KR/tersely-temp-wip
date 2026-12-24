<!-- `UPDATE_GENERATED=1 cargo test --lib rules::page` writes this page from the code of the rule. Do not edit it. -->

# `banner`

A banner comment.

The default severity is `error`.
The rule checks only comments.
The rule has no fix.

## What it reports

The rule reports a line of five or more of one of the characters `=`, `-`, `*`, `#`, `/`, `~`, `_` and `+`.
It also reports a title between two runs of three or more of one of these characters.
It does not read a doc comment whose format `[doc-formats]` names.

## Why

A comment says what the code cannot say, and a decoration says nothing.

## Examples

The rule reports this text:

```python
# =========
# The parser
# =========
```

The rule does not report this text:

```python
# The parser reads the header first.
```

## Resolve a finding

- Delete the decoration.
- Retain a title only as a full sentence about the code below.
- Put prose between `tersely-not[banner]: <why it is prose>` and `tersely-on`, and every rule reads it.
