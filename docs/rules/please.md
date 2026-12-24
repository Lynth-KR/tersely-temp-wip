<!-- `UPDATE_GENERATED=1 cargo test --lib rules::page` writes this page from the code of the rule. Do not edit it. -->

# `please`

A courtesy word: `please` or `congratulations`.

The default severity is `warning`.
The rule checks comments, documents and commit messages.
The rule has no fix.

## What it reports

The rule reports `please` and `congratulations`.
`ceremony` reports `Please note`, so this rule skips it.

## Why

A comment states a fact or an instruction, so a courtesy word adds nothing to it.

## Examples

The rule reports this text:

```text
Please do not call this twice.
Congratulations, the build passed.
```

The rule does not report this text:

```text
Do not call this twice.
The build passed.
Please note that the cache is cold.
```

## Resolve a finding

- Write the instruction itself, such as `Use X instead.` in place of `Please use X instead.`.
- Delete `congratulations`.
