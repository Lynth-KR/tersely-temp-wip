<!-- `UPDATE_GENERATED=1 cargo test --lib rules::page` writes this page from the code of the rule. Do not edit it. -->

# `repeated-word`

A function word that repeats right after itself.

The default severity is `warning`.
The rule checks comments, documents and commit messages.
The rule has no fix.

## What it reports

The rule reports a function word that occurs twice in a row, such as `the the`.
A line break can be between the two words.
It reads only frequent function words, such as `the`, `to`, `and` and `of`, so `or or` is no finding.
A repeated name or value is normal in code, such as `0 0` in a table.
A pair that a slash or a hyphen touches, such as `logical-and and`, is no finding.

## Why

Such a pair is usually a typing error, and it interrupts the reader.
`that that` is a finding too: it is correct English, but a technical text is clearer without it.

## Examples

The rule reports this text:

```text
The the buffer is full.
We copy the
the buffer.
Say that that case is rare.
```

The rule does not report this text:

```text
The buffer is full.
The value is 0 0.
Pass x x to the macro.
It is useful for for/each loops.
Logical-and and logical-or do not inline.
```

## Resolve a finding

- If one word is an accident, delete it.
- If one word is a typo of another word, correct it.
- If both words are correct, rephrase the sentence.
