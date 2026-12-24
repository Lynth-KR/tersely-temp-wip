<!-- `UPDATE_GENERATED=1 cargo test --lib rules::page` writes this page from the code of the rule. Do not edit it. -->

# `cliches`

An idiom that says nothing precise.

The default severity is `warning`.
The rule checks comments, documents and commit messages.
The rule has no fix.

## What it reports

The rule reports an idiom that replaces a fact, such as `bite the bullet` or `back to square one`.
It skips an idiom that another rule reports as a whole, such as `needless to say` (`vocabulary`).

## Why

The idiom replaces the fact, and a reader who does not know the idiom cannot learn the fact.

## Examples

The rule reports this text:

```text
This is a blast from the past.
We bite the bullet here.
```

The rule does not report this text:

```text
This is an old format.
We accept the cost here.
The loop stores the bytes in a word.
Draw the line from a to b.
Needless to say, the cache is cold.
```

## Resolve a finding

State in plain words what happens.
