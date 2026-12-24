<!-- `UPDATE_GENERATED=1 cargo test --lib rules::page` writes this page from the code of the rule. Do not edit it. -->

# `unused-suppression`

A rule in a Tersely directive that suppresses no finding.

The default severity is `warning`.
The rule has no fix.

## What it reports

The rule reports a rule in a directive of Tersely that suppresses no finding.
It also reports a `tersely-not` that disables no judgment.

## Why

Such a directive hides the next error of the rule at its place.

## Examples

The rule reports this text:

```python
# tersely-ignore-next-line[modals]: the line quotes a style guide.
# You can stop.
```

The rule does not report this text:

```python
# You can stop.
```

## Resolve a finding

- Delete the directive, and also its `tersely-on` if it has one.
- If the directive names several rules, delete the rules that suppress nothing.
