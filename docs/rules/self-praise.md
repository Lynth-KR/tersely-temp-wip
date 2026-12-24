<!-- `UPDATE_GENERATED=1 cargo test --lib rules::page` writes this page from the code of the rule. Do not edit it. -->

# `self-praise`

A comment that rates the code.

The default severity is `error`.
The rule checks comments, documents and commit messages.
The rule has no fix.

## What it reports

The rule reports a phrase that rates the code, such as `for better readability`, `gracefully` and `This ensures that`.
`headers` reports `Best Practices` in a heading, so this rule skips it there.

## Why

A reader cannot check a rating against the code, and no compiler enforces it.

## Examples

The rule reports this text:

```text
Split this helper for better readability.
Handle missing keys gracefully.
```

The rule does not report this text:

```text
Return an error when a key is missing.
## Best Practices
```

## Resolve a finding

- State what the code does or prevents.
- State why the choice is right.
- If the text already states it, delete the phrase.
