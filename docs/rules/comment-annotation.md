<!-- `UPDATE_GENERATED=1 cargo test --lib rules::page` writes this page from the code of the rule. Do not edit it. -->

# `comment-annotation`

A comment annotation, such as `TODO`, without its keyword in capitals, a colon, a blank and its text.

The default severity is `error`.
The rule checks only comments.
`tersely check --fix --unsafe-fixes` applies its unsafe fix.
The fix changes no file of a language whose doc format `[doc-formats]` does not name.

## What it reports

The rule reports an annotation at the start of a line in another form than `TODO: text` or `TODO(owner): text`.
The keywords are `TODO`, `FIXME`, `XXX`, `HACK`, `OPTIMIZE`, `REVIEW`, `NOTE` and `BUG`.

These forms are findings:

- `todo:` in small letters
- `TODO text` without a colon
- `TODO:text` without a blank
- `TODO:` without text on its line or the next one

Only `TODO` and `FIXME` count in small letters, and only before a colon or an owner, because the other keywords are words of prose.
In Go, `TODO(uid) text` needs no colon, because `go/doc` reads a note with or without it.

## Why

Tersely requires one form for every comment.
Other linters check the form of an annotation too, such as Ruff (`TD`) and `RuboCop`.

## Examples

The rule reports this text:

```python
# todo: retry after a reconnect.
x = 1
```

The rule does not report this text:

```python
# TODO: Retry after a reconnect.
x = 1
```

## Resolve a finding

- Write the keyword in capitals, then a colon, a blank and the text.
- If the annotation has no text, write what it asks for.

`tersely check --fix` alone writes the blank after the colon.
The capitals and the colon need `--unsafe-fixes`.
The rule writes no colon before a mark, such as the dash of `FIXME - text`, or before a text on the next line.
