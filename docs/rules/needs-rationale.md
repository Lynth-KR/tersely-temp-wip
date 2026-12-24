<!-- `UPDATE_GENERATED=1 cargo test --lib rules::page` writes this page from the code of the rule. Do not edit it. -->

# `needs-rationale`

The fixed line above code whose reason no comment states.

The default severity is `warning`.
The rule checks comments, documents and commit messages.
The rule has no fix.

## What it reports

The rule reports one fixed line in capitals, which says that the implementation below it needs a comment with its rationale.
The skills `tersely-audit` and `tersely-review` write that line above code whose reason no comment states.
A line break between its words does not hide it.

## Why

The line marks code whose reason no comment states yet.
It stays until a comment states the reason or a person asks for its deletion.
So `tersely check --select needs-rationale --min-severity warning` lists each place that remains.
A configuration that ignores the text or lowers the severity of the rule hides the line from that list.

## Examples

The rule reports this text:

```text
THE IMPLEMENTATION BELOW IS NON-OBVIOUS AND NEEDS A COMMENT EXPLAINING THE RATIONALE.
```

The rule does not report this text:

```text
The implementation below is non-obvious and needs a comment explaining the rationale.
Most rows are short sums, so a short sum merges in place.
```

## Resolve a finding

- Replace the line with a comment that states the reason.
- If you do not know the reason, search for it with the skill `tersely-find-rationale`, which reads the code, its tests and its commits.
