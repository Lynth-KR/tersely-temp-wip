<!-- `UPDATE_GENERATED=1 cargo test --lib rules::page` writes this page from the code of the rule. Do not edit it. -->

# `british`

A British spelling outside an identifier.

The default severity is `error`.
The rule checks comments, documents and commit messages.
The rule has no fix.

## What it reports

The rule reports a British spelling, such as `colour` or `normalise`.
A spelling inside an identifier, such as `snake_case` or `camelCase`, is no finding.

## Why

With one spelling, each word has the same form in the whole project.
ASD-STE100 (Simplified Technical English), Issue 9, requires American spelling (rule 1.14).

## Examples

The rule reports this text:

```python
# Normalise the colour.
```

The rule does not report this text:

```python
# Normalize the color.
```

## Resolve a finding

Use the American spelling.
If the text cites a document in British English, put it between `tersely-off[british]: <reason>` and `tersely-on`.
