<!-- `UPDATE_GENERATED=1 cargo test --lib rules::page` writes this page from the code of the rule. Do not edit it. -->

# `em-dash`

The em dash.

The default severity is `error`.
The rule checks comments, documents and commit messages.
The rule has no fix.

## What it reports

The rule reports an em dash.

## Why

An em dash usually adds a second statement to a sentence, and Tersely asks for one fact in each sentence.
It is also a character outside ASCII.

## Examples

The rule reports this text:

```text
Use commas — not dashes.
```

The rule does not report this text:

```text
Use commas, not dashes.
```

## Resolve a finding

Use commas, parentheses or a new sentence.
