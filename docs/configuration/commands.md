# Settings of the commands

These settings change how the commands of Tersely work.

## `required-version`

This setting is the condition that the version of Tersely must meet.
If the version does not meet it, Tersely treats the configuration as [an error](index.md#the-configuration-file), and a command exits with status 2.

The value is a version specifier, and by default a project accepts every version.
A specifier contains one or more comparisons that commas separate, with `==`, `!=`, `>=`, `<=`, `>` or `<`.

```toml
required-version = ">=0.0.5"
```

`">=0.0.5,<0.1"` is a specifier with two comparisons, and the version must meet both.

## `trailers`

This setting lists the keys of the trailers that `tersely check-msg` does not check.

The value is a list of strings, and the default is an empty list.
The comparison with a key ignores case.

```toml
trailers = ["Jira", "Reviewed-on"]
```

The setting adds to these trailers, which `check-msg` always skips in the last paragraph of a message:

- Each key that ends in `-by`, such as `Signed-off-by` or `Co-authored-by`
- `Change-Id`, `Fixes`, `Closes`, `Resolves`, `Refs`, `See-also`, `Cc`, `Bug`, `Link`, `Issue` and `Ticket`

The rules check a line with another key, such as `Reason: this should never happen.`.

## `diff-algorithm`

This setting is the algorithm of the diffs of Tersely, with the names of git.
`check --fix-dry-run`, `check --comments-only`, `check --same-structure` and `deletions` use it.
`--diff-algorithm` of the command line replaces it.

The value is one of these strings, and the default is `"myers"`:

- `"myers"` limits the cost of its search as git does, so a diff of many changed lines stays fast.
- `"minimal"` searches for the smallest set of changes without a limit, and is slow when many lines change.
- `"patience"` and `"histogram"` anchor the diff on the lines that occur rarely.

```toml
diff-algorithm = "histogram"
```
