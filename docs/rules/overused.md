<!-- `UPDATE_GENERATED=1 cargo test --lib rules::page` writes this page from the code of the rule. Do not edit it. -->

# `overused`

A word that generated text overuses.

The default severity is `suggestion`.
The rule checks comments, documents and commit messages.
The rule has no fix.

## What it reports

The rule reports a word that generated text overuses, such as `robust`, `comprehensive` or `leverage`.
One of these words can be exactly right in a sentence, so the severity is `suggestion`.
`self-praise` reports `seamlessly`, so this rule skips it.

## Why

The word is correct English, but generated text uses it far more often than other text.
One finding means little, and many findings in one text mean more.

## Examples

The rule reports this text:

```text
Leverage a robust pipeline to streamline builds.
```

The rule does not report this text:

```text
Use a single pipeline to speed up builds.
Replace spaces with an underscore.
Identifier names allow underscores.
```

## Resolve a finding

- Use a plain word that says what it means, such as `use` for `utilize`.
- Delete the word if the sentence has the same meaning without it.
- If the word is the exact term, retain it.
