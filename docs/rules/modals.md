<!-- `UPDATE_GENERATED=1 cargo test --lib rules::page` writes this page from the code of the rule. Do not edit it. -->

# `modals`

A modal verb other than `can`, `will` or `must`.

The default severity is `error`.
The rule checks comments, documents and commit messages.
The rule has no fix.

## What it reports

The rule reports `should`, `would`, `may`, `might`, `could` and `shall`.
It accepts `can`, `will` and `must`.
A verb in capitals, such as `SHOULD`, is no finding, and neither is `May`, the name of a month.

## Why

Such a verb allows two readings, so a reader must guess the strength of the claim.
For example, `should` can state a requirement, advice or an expectation, and `may` can state a permission or a possibility.

## Examples

The rule reports this text:

```python
# The index should never be negative here.
```

The rule does not report this text:

```python
# `parse` rejects a negative index, so the index cannot be negative here.
```

## Resolve a finding

- For a requirement on a caller or a user, use `must`.
- For a possibility or a permission, use `can`, and retain its condition.
- For a result that follows, use `will`.
- For an expectation or advice, state the fact behind it, with its reason or its condition.
