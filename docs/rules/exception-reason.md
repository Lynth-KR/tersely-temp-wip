<!-- `UPDATE_GENERATED=1 cargo test --lib rules::page` writes this page from the code of the rule. Do not edit it. -->

# `exception-reason`

A linter exception with no reason next to it.

The default severity is `error`.
The rule checks only comments.
The rule has no fix.

## What it reports

The rule reports a suppression of another linter without a reason next to it, such as these:

- `# noqa: E501` in Python
- `//nolint:govet` in Go
- `// NOLINT` in C++
- An exclusion from the coverage, such as `# pragma: no cover`
- An `allow` or `expect` attribute of Rust

The reason is at least three words on the line of the suppression, or a plain comment on the line above it.
In Rust, the argument `reason` of the attribute is a reason too.

## Why

A suppression hides an error, and the next reader must know why the code needs it.

## Examples

The rule reports this text:

```python
x = 1  # noqa: E501
```

The rule does not report this text:

```python
x = 1  # noqa: E501 The URL is longer than a line.
```

## Resolve a finding

- State the reason next to the suppression, or in Rust in `reason = "..."`.
- If the code does not show the reason, ask for it.
- If the check passes without the suppression, delete it.
