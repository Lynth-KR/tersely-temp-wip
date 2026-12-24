<!-- `UPDATE_GENERATED=1 cargo test --lib rules::page` writes this page from the code of the rule. Do not edit it. -->

# `vague-reasons`

A reason without the reason.

The default severity is `error`.
The rule checks comments, documents and commit messages.
The rule has no fix.

## What it reports

The rule reports a phrase in the place of a reason or a result, such as `for various reasons`, `this is by design` or `as expected`.

## Why

The text claims that a reason exists and does not state it.

## Examples

The rule reports this text:

```text
Skip this check for performance reasons.
Keep the old flag for legacy reasons.
```

The rule does not report this text:

```text
Skip this check because hashing 10,000 glyphs takes 400 ms.
```

## Resolve a finding

- State the reason or the expected result if the code or its history shows it.
- If the text already states it, delete the phrase.
- If neither shows the reason, ask for it.
- If nobody knows the reason, write that, because a vague phrase implies that someone knows it.
