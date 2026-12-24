<!-- `UPDATE_GENERATED=1 cargo test --lib rules::page` writes this page from the code of the rule. Do not edit it. -->

# `ordinals`

`Firstly`, `secondly` or `thirdly`.

The default severity is `warning`.
The rule checks comments, documents and commit messages.
The rule has no fix.

## What it reports

The rule reports `firstly`, `secondly` and `thirdly`.

## Why

`First`, `second` and `third` are adverbs already, so the suffix adds no meaning.

## Examples

The rule reports this text:

```text
Firstly, open the file.
Secondly, read the header and thirdly, check it.
```

The rule does not report this text:

```text
First, open the file.
The second step reads the header.
Then check the header third.
```

## Resolve a finding

Write `first`, `second` or `third`.
