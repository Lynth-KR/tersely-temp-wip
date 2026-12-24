<!-- `UPDATE_GENERATED=1 cargo test --lib rules::page` writes this page from the code of the rule. Do not edit it. -->

# `empty-qualifiers`

An adjective that narrows nothing.

The default severity is `error`.
The rule checks comments, documents and commit messages.
The rule has no fix.

## What it reports

The rule reports a qualifier that narrows nothing, such as `the appropriate handler`, `the given request`, `as needed` and `if applicable`.

## Why

Such a qualifier leaves open which thing, when or how.
In `Returns the appropriate handler for the given request`, no word says which handler is appropriate.

## Examples

The rule reports this text:

```text
Select the appropriate handler for the given request.
Format the output as needed.
```

The rule does not report this text:

```text
Select the HTTP handler for the POST request.
Format the output as UTF-8.
```

## Resolve a finding

- Name the thing, such as the parameter in place of `the given value`.
- State the condition in place of `as needed` or `if applicable`.
- Delete the qualifier if the sentence has the same meaning without it.
- If the code does not show the fact, ask for it.
