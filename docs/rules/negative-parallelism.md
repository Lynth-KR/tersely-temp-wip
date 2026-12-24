<!-- `UPDATE_GENERATED=1 cargo test --lib rules::page` writes this page from the code of the rule. Do not edit it. -->

# `negative-parallelism`

The pattern `It is not just X, it is Y`.

The default severity is `error`.
The rule checks comments, documents and commit messages.
The rule has no fix.

## What it reports

The rule reports the pattern `It is not just X, it is Y`, and its forms `not only X but also Y` and `less about X and more about Y`.
The two halves are in one sentence, or in two sentences next to each other for `It is not a X. It is a Y.`.
The words of the pattern can be on different lines.

## Why

In the structure of a sentence, this pattern is the most reliable sign of generated text.

## Examples

The rule reports this text:

```text
It is not just a linter — it is a workflow.
This is not only faster but also safer.
This is not only 3.5 times faster but also safer.
This is not a bug. It is a feature.
It's not a bug. It's a feature.
```

The rule does not report this text:

```text
This linter checks style and reports errors.
This value is not the user's setting. It is cleared on reset.
The pointer is not null. It is the head of the list.
This is not only fast. We like it, but also use it.
```

## Resolve a finding

State each distinct claim directly.
