<!-- `UPDATE_GENERATED=1 cargo test --lib rules::page` writes this page from the code of the rule. Do not edit it. -->

# `terms`

A name that the project replaces with its own term.

The default severity is `warning`.
The rule checks comments, documents and commit messages.
`tersely check --fix --unsafe-fixes` applies its unsafe fix.
The fix changes no file of a language whose doc format `[doc-formats]` does not name.

## What it reports

The rule reports each name that `[terms]` of the configuration replaces with a term of the project.
Without `[terms]`, the rule finds nothing.

With this configuration, the rule reports `record` and `entry`, and the message names `row`:

```toml
[terms]
row = ["record", "entry"]
```

The rule matches whole words and ignores their case.
A line break can be between two words of a name.

## Why

With one name for each thing, a reader does not search for a difference between two names.

## Resolve a finding

- Use the term of the project.
- If the name means another thing at its place, retain it with a directive, such as `tersely-ignore[terms]: <what it means there>`.

The fix is unsafe, because the name can mean another thing at its place.
It changes no name that a line break or markup splits.
