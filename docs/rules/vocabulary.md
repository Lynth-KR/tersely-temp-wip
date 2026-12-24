<!-- `UPDATE_GENERATED=1 cargo test --lib rules::page` writes this page from the code of the rule. Do not edit it. -->

# `vocabulary`

A phrase that marks generated text.

The default severity is `error`.
The rule checks comments, documents and commit messages.
The rule has no fix.

## What it reports

The rule reports a phrase that marks generated text, such as `delve`, `tapestry` or `in conclusion`.
The words of a phrase can be on different lines.

## Why

Such a phrase marks the text as generated, and a plain word states the same fact.

## Examples

The rule reports this text:

```text
Let's dive in and unlock the power of fonts.
This change is a game-changer.
In today's fast moving and highly connected world, builds slow down.
```

The rule does not report this text:

```text
Read the configuration and load each font.
```

## Resolve a finding

- Use the plain word that says what it means.
- Delete the phrase if the sentence has the same meaning without it.
