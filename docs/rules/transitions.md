<!-- `UPDATE_GENERATED=1 cargo test --lib rules::page` writes this page from the code of the rule. Do not edit it. -->

# `transitions`

A stock connective, such as `Moreover`.

The default severity is `suggestion`.
The rule checks comments, documents and commit messages.
The rule has no fix.

## What it reports

The rule reports a stock connective at the start of a sentence, such as `Moreover,`, `Ultimately,` or `That said,`.

## Why

Generated text uses such connectives at almost every paragraph boundary.
One of them is normal, but many of them in one text are a sign of generated text.

## Examples

The rule reports this text:

```text
Moreover, the cache persists across runs.
That said, the parser rejects empty input.
```

The rule does not report this text:

```text
The cache persists across runs.
The parser rejects empty input.
```

## Resolve a finding

- If the sentences have a relation, such as a cause or a contrast, join them with `because`, `so` or `but`.
- Otherwise delete the connective.
