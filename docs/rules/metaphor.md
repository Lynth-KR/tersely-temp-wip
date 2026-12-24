<!-- `UPDATE_GENERATED=1 cargo test --lib rules::page` writes this page from the code of the rule. Do not edit it. -->

# `metaphor`

An analogy in place of a mechanism.

The default severity is `error`.
The rule checks comments, documents and commit messages.
The rule has no fix.

## What it reports

The rule reports a comparison or a figure of speech, such as `acts as a`, `think of this as`, `akin to` and `load-bearing`.
A literal use, such as `reads as a float` or `load-bearing wall`, is no finding.

## Why

A comparison or a figure of speech does not say what the code does.

## Examples

The rule reports this text:

```text
You can think of this queue as a ring.
This field acts as a lock.
The caching story is the same.
```

The rule does not report this text:

```text
This queue stores items in a fixed-size ring.
This field guards concurrent writes.
The parser reads the value as a float.
The parser reads the header as an integer.
Store a sentinel byte at the end.
Return the sentinel if the option has no default.
Write the user story in the tracker.
```

## Resolve a finding

- State in literal words what the thing is or does.
- If two things are alike, state how they are alike.
- If the sentence says nothing without the comparison, delete it.
