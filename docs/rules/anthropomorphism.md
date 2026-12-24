<!-- `UPDATE_GENERATED=1 cargo test --lib rules::page` writes this page from the code of the rule. Do not edit it. -->

# `anthropomorphism`

A phrase that describes code as a person, such as `wants to`.

The default severity is `suggestion`.
The rule checks comments, documents and commit messages.
The rule has no fix.

## What it reports

The rule reports a phrase that attributes an intention or knowledge to code, such as `wants to`, `knows about` and `is responsible for`.
The rule cannot distinguish code from a person, so its severity is `suggestion`.

## Why

Such a phrase hides the behavior, and a reader cannot predict from it what the code does.
For example, `The parser wants a trailing newline` does not say that the parser reports an error without one.

## Examples

The rule reports this text:

```text
The parser wants a trailing newline.
This module is responsible for glyph layout.
The solver doesn't like empty input.
The solver does not like empty input.
```

The rule does not report this text:

```text
The parser fails without a trailing newline.
This module computes glyph layout.
```

## Resolve a finding

- State what the code does.
- If the caller must do something, state what the caller must do.
- If the subject is a person, retain the phrase.
