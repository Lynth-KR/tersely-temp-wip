<!-- `UPDATE_GENERATED=1 cargo test --lib rules::page` writes this page from the code of the rule. Do not edit it. -->

# `ceremony`

A phrase that announces an explanation, such as `Note that`.

The default severity is `suggestion`.
The rule checks comments, documents and commit messages.
The rule has no fix.

## What it reports

The rule reports a phrase that announces an explanation, such as `Note that`, `Under the hood` and `At a high level`.
`Note that` and `Please note` count only at the start of a sentence.

## Why

The announcement is not the explanation, and the sentence says the same without it.

## Examples

The rule reports this text:

```text
Note that the cache clears on restart.
Under the hood, the solver runs twice.
```

The rule does not report this text:

```text
The cache clears on restart.
The solver runs twice.
Add a release note that lists the fix.
Keep a please note label in the template.
```

## Resolve a finding

Delete the phrase, and retain the rest of the sentence.
