<!-- `UPDATE_GENERATED=1 cargo test --lib rules::page` writes this page from the code of the rule. Do not edit it. -->

# `empty-comment`

A comment without text on lines of its own, such as `//` alone, `/** */` or an empty docstring.

The default severity is `error`.
The rule checks only comments.
`tersely check --fix --unsafe-fixes` applies its unsafe fix.
The fix changes no file of a language whose doc format `[doc-formats]` does not name.

## What it reports

The rule reports a comment on lines of its own that contains no text, such as `//` alone or `/* */`.
An empty `/** */` or an empty docstring is a finding only if `[doc-formats]` names a format of its language.

These lines are no findings:

- An empty comment after code, because it prevents a formatter from joining the line to the next one
- An empty line inside a comment with text, because it separates two paragraphs

## Why

A comment without text says nothing.
Clippy (`empty_docs`) and `RuboCop` (`Layout/EmptyComment`) report it too.

## Examples

The rule reports this text:

```python
x = 1
#
y = 2
```

The rule does not report this text:

```python
x = 1
y = 2
```

## Resolve a finding

- Delete the comment.
- Write what the comment means.

The unsafe fix deletes the comment with its lines.
It deletes no docstring, and no comment that shares a line with code.
