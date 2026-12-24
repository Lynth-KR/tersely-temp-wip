<!-- `UPDATE_GENERATED=1 cargo test --lib rules::page` writes this page from the code of the rule. Do not edit it. -->

# `timeless`

A word that dates the text: `currently` or `soon`.

The default severity is `suggestion`.
The rule checks comments, documents and commit messages.
The rule has no fix.

## What it reports

The rule reports `currently` and `soon`.
`currently` is correct for the state of a value at run time, such as `the buffer that is currently open`.
The rule cannot distinguish that use, so its severity is `suggestion`.
`as soon as` is no finding, because it names an order and no date.
`latest` is no finding, because it usually names the newest of several values.

## Why

Such a word becomes outdated when the code changes, and a reader cannot determine until when the claim is true.

## Examples

The rule reports this text:

```text
The parser currently ignores tabs.
The flag goes away soon.
```

The rule does not report this text:

```text
The parser ignores tabs since 1.2.
The command selects the latest patch release.
Stop as soon as the buffer is full.
```

## Resolve a finding

- Delete the word if the sentence is true without it.
- State the version, such as `since 1.2` or `before 2.0`.
- State the condition that limits the claim.
- If `currently` names the state of a value at run time, retain it.
