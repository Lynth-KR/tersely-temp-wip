<!-- `UPDATE_GENERATED=1 cargo test --lib rules::page` writes this page from the code of the rule. Do not edit it. -->

# `contractions`

A contraction.

The default severity is `error`.
The rule checks comments, documents and commit messages.
The rule has no fix.

## What it reports

The rule reports a contraction, such as `don't`, `it's` or `we're`.
A possessive, such as `the recipe's name`, is no finding.
Before `'s`, the rule reads only `it`, `that`, `there`, `here`, `what`, `who`, `he`, `she` and `let`.
So `where's` is no finding.

## Why

A reader whose first language is not English reads the full form with less doubt.
ASD-STE100 (Simplified Technical English), Issue 9, excludes contractions too (rule 4.2).

## Examples

The rule reports this text:

```text
Do not assume it's empty.
We'll skip files that don't match.
```

The rule does not report this text:

```text
Check the recipe's output and the user's font.
Do not assume it is empty.
```

## Resolve a finding

Write the full form, such as `do not` or `it is`.
If the full form contains a modal verb such as `should`, `modals` reports it.
