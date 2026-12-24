<!-- `UPDATE_GENERATED=1 cargo test --lib rules::page` writes this page from the code of the rule. Do not edit it. -->

# `latin`

A Latin word or a short form that English writes in full: `viz.`, `ergo`, `a.k.a` and `approx.`.

The default severity is `suggestion`.
The rule checks comments, documents and commit messages.
The rule has no fix.

## What it reports

The rule reports `viz.`, `ergo`, `a.k.a` and `approx.`.
It reads the case, so the name `ERGO` of a project is no finding.
`ambiguity` reports `e.g.` and `i.e.`, so this rule skips them.

## Why

A reader who does not know the short form must search for its meaning.

## Examples

The rule reports this text:

```text
The cache is full, viz. the buffer.
Ergo, we add 8 to the offset.
The value is a.k.a. the key.
```

The rule does not report this text:

```text
The cache is full, that is, the buffer.
The presolve of the restart takes long (ERGO-Code/HiGHS#3771).
The value is about 8.
```

## Resolve a finding

- For `viz.`, write `namely`.
- For `ergo`, write `so` or `therefore`.
- For `a.k.a`, write `also known as`.
- For `approx.`, write `about`.
