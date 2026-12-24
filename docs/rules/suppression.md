<!-- `UPDATE_GENERATED=1 cargo test --lib rules::page` writes this page from the code of the rule. Do not edit it. -->

# `suppression`

An invalid directive of Tersely.

The default severity is `error`.
The rule has no fix.
Nothing can suppress the rule.

## What it reports

The rule reports an invalid directive of Tersely, such as these:

- A directive without a reason, or with a reason of fewer than three words
- A directive with an unknown rule, or with a rule that nothing can suppress
- A `tersely-off` or a `tersely-not` without a `tersely-on` after it, and a `tersely-on` without one of them before it
- A `tersely-on` with a rule list or a reason
- A `tersely-not` with a rule other than `aligned`, `banner` or `code-like-comment`

## Why

An invalid directive suppresses no finding, although its author expects that it does.
But an invalid `tersely-not` can still disable its judgments.

## Examples

The rule reports this text:

```python
# tersely-ignore-next-line[modals]
# You may stop.
```

The rule does not report this text:

```python
# tersely-ignore-next-line[modals]: the line quotes a style guide.
# You may stop.
```

## Resolve a finding

- Name the rules in brackets, and state a reason of at least three words after a colon.
- Name a rule by its ID, as `tersely rules` prints it.
- Write `tersely-on` alone, after the text that `tersely-off` or `tersely-not` opens.
