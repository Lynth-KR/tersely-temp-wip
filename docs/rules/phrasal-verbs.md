<!-- `UPDATE_GENERATED=1 cargo test --lib rules::page` writes this page from the code of the rule. Do not edit it. -->

# `phrasal-verbs`

An idiomatic phrasal verb.

The default severity is `error`.
The rule checks comments, documents and commit messages.
The rule has no fix.

## What it reports

The rule reports an idiomatic phrasal verb, such as `leave out` or `set up`.
Up to two words can be between the verb and the particle, as in `set it up`.
A preposition, a conjunction or a similar word between them prevents the finding.

## Why

The meaning of a phrasal verb does not follow from its words, and one phrasal verb can have several meanings.
ASD-STE100 (Simplified Technical English), Issue 9, excludes phrasal verbs too (rule 9.3).

## Examples

The rule reports this text:

```text
Set up the build directory.
Set it up before running tests.
Set the flag up before running tests.
Put the release off until Monday.
We carried out the measurement.
Do not leave out을 a step.
Callers that need to tell them apart read the code.
```

The rule does not report this text:

```text
Move each edge out of the cell.
Two items were left with none out of four.
User rules take precedence over defaults.
These tables hold data on each glyph.
Pass --made-up to filter generated names.
Count items in a list and avoid write out of bounds.
Choose the layout by hand over the default.
```

## Resolve a finding

Use one verb with the exact meaning.
The message names an example, such as `omit` for `leave out`.
