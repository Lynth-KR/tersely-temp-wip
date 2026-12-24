<!-- `UPDATE_GENERATED=1 cargo test --lib rules::page` writes this page from the code of the rule. Do not edit it. -->

# `tricolon`

Three adverbs or three comparatives in a row.

The default severity is `suggestion`.
The rule checks comments, documents and commit messages.
The rule has no fix.

## What it reports

The rule reports three adverbs or three comparatives in a list with a comma before `and`, such as `quickly, cleanly, and reliably`.
Three nouns, such as `buffer, parser, and writer`, are no finding.

## Why

One modifier is often enough where a text has three.

## Examples

The rule reports this text:

```text
The parser runs quickly, cleanly, and reliably.
The new build is faster, smaller, and simpler.
The text is more clear, more short, and more direct.
```

The rule does not report this text:

```text
The parser validates headers, tables, and glyphs.
Read the buffer, parser, and writer.
Add the family, assembly, and supply.
```

## Resolve a finding

Retain each modifier that states a claim of its own, and delete the others.
