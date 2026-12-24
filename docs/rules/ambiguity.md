<!-- `UPDATE_GENERATED=1 cargo test --lib rules::page` writes this page from the code of the rule. Do not edit it. -->

# `ambiguity`

A short form that leaves its meaning to the reader, such as `and/or`, `etc.` or `e.g.`.

The default severity is `error`.
The rule checks comments, documents and commit messages.
The rule has no fix.

## What it reports

The rule reports `and/or`, `etc.`, `e.g.`, `i.e.`, `and so on`, and phrases such as `if necessary` and `as required`.
A path with a slash, such as `src/engine/main.rs`, is no finding.
`empty-qualifiers` reports `if applicable`, so this rule skips it.

## Why

Such a short form leaves its meaning to the reader: which alternatives, which items or which condition.

## Examples

The rule reports this text:

```text
Pass a font and/or a recipe.
Check the headers, tables, etc.
Check the headers, etcetera.
Pass a font and / or a recipe.
```

The rule does not report this text:

```text
Edit src/engine/main.rs first.
Read docs/dev/writing.md before committing.
Read /etc/hosts before connecting.
Skip the check if applicable.
Start etcd before the test.
```

## Resolve a finding

- For `and/or`, name the alternatives, such as `a font, a recipe or both`.
- For `etc.` and `and so on`, name the remaining items, or introduce the list with `such as`.
- For `e.g.`, write `for example` or `such as`, and for `i.e.`, write `that is`.
- For `if necessary`, state the condition.
- If the code does not show the meaning, ask for it.
