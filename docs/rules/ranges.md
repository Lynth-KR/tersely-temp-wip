<!-- `UPDATE_GENERATED=1 cargo test --lib rules::page` writes this page from the code of the rule. Do not edit it. -->

# `ranges`

A range that `from` or `between` introduces and a hyphen joins.

The default severity is `warning`.
The rule checks comments, documents and commit messages.
The rule has no fix.

## What it reports

The rule reports a range with `from` or `between` and a hyphen, such as `from 1-5`.
A date, such as `from 1904-01-01`, is no finding.

## Why

The word and the hyphen state the range twice, and a reader cannot determine whether `between 4-7` includes 7.

## Examples

The rule reports this text:

```text
Use from 1-5 workers.
The loop runs between 4 - 7 times.
```

The rule does not report this text:

```text
Use 1-5 workers.
Use from 1 to 5 workers.
Use between 4 and 7 workers.
The log starts from 1904-01-01.
```

## Resolve a finding

- Write the hyphen alone, such as `4-7`.
- Write the words alone, such as `from 4 to 7`.
