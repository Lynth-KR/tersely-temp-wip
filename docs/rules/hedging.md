<!-- `UPDATE_GENERATED=1 cargo test --lib rules::page` writes this page from the code of the rule. Do not edit it. -->

# `hedging`

A hedge, such as `arguably`.

The default severity is `suggestion`.
The rule checks comments, documents and commit messages.
The rule has no fix.

## What it reports

The rule reports a hedge, such as `arguably`, `generally speaking` or `in most cases`.

## Why

A hedge sounds careful, but it does not say when the claim is true.

## Examples

The rule reports this text:

```text
Generally speaking, this path is faster.
Ideally, the buffer stays small.
```

The rule does not report this text:

```text
This path runs in constant time.
Keep the buffer under 4 KB.
```

## Resolve a finding

- If the code shows when the claim is true, state that condition.
- If the claim is always true, delete the hedge.
- Otherwise retain the hedge, because it states how often the claim is true.
