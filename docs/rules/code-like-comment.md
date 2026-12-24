<!-- `UPDATE_GENERATED=1 cargo test --lib rules::page` writes this page from the code of the rule. Do not edit it. -->

# `code-like-comment`

A plain comment that looks like code.

The default severity is `error`.
The rule checks only comments.
The rule has no fix.

## What it reports

The rule reports a run of lines of a plain comment that have the form of code.
The form alone does not show whether the text is commented-out code, a formula, a diagram or a list of values.
If `[doc-formats]` names the format of a doc comment, that format determines what is code, and the rule skips the comment.

## Why

No rule of prose reads such a line, so prose in it escapes every rule of prose.
Commented-out code also becomes outdated, and the history of git retains it.

## Examples

The rule reports this text:

```python
# total = compute(items)
# if total > limit:
#     raise ValueError(total)
x = 1
```

The rule does not report this text:

```python
# The total stays under the limit.
x = 1
```

## Resolve a finding

- Delete commented-out code.
- Put an example, a formula or a diagram in a fence.
- Put a command after a `$ ` or `>>>` prompt.
- State the meaning of a name or a value in a sentence.
- Put code that must stay between `tersely-off[code-like-comment]: <why it stays>` and `tersely-on`.
- Put prose between `tersely-not[code-like-comment]: <why it is prose>` and `tersely-on`, and every rule reads it.
