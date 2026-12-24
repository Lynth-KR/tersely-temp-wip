<!-- `UPDATE_GENERATED=1 cargo test --lib rules::page` writes this page from the code of the rule. Do not edit it. -->

# `headers`

A heading of a template.

The default severity is `suggestion`.
The rule checks only headings.
The rule has no fix.

## What it reports

The rule reports a heading of a template, such as `Understanding ...`, `Why ... Matters`, `Key Takeaways` or `Best Practices`.

## Why

Generated documents often use such headings, and the heading does not say what its section contains.

## Examples

The rule reports this text:

```text
## Why Caching Matters
## Mastering Font Merging
## Best Practices
```

The rule does not report this text:

```text
## Cache Eviction Policy
## Merging Two Fonts
```

## Resolve a finding

State what the section covers.
