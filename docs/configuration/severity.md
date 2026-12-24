# Settings of the severity

Each finding has the severity of its rule: `suggestion`, `warning` or `error`.
[Severity](../reference/output.md#severity) describes what each severity means, and [Rules](../rules/index.md) lists the default severity of each rule.

Every rule applies to a project, and no setting disables a rule or selects some rules.
To hide the findings of a rule, set its severity to `suggestion`, because the output shows errors and warnings by default.
`suppression` and `unreadable` cannot be in a table of this page, because nothing can suppress their findings.
A configuration that contains `select`, `ignore` or `per-file-ignores` is an error, and its message names the replacement.

## `severity`

This setting replaces the default severity of a rule.

The value is a table from a rule ID to a severity, and the default is an empty table.

```toml
[severity]
sentence-length = "warning"
overused = "warning"
```

## `per-file-severity`

This setting sets the severity of a rule in the files that a glob matches.
In those files, it replaces the severity of `severity` and the default severity of the rule.

The value is a table from a glob to a table from a rule ID to a severity, and the default is an empty table.
A glob matches the path from the folder of the configuration file that contains it, and `*` also matches `/`.

```toml
[per-file-severity]
"*.md" = { ambiguous-sentence-boundary = "suggestion" }
"docs/*.md" = { ambiguous-sentence-boundary = "warning" }
```

If two globs match one file and set one rule, the later glob wins, as in EditorConfig.
So write a narrow glob, such as `"docs/*.md"`, after a wide one, such as `"*.md"`.

## `extend-per-file-severity`

This setting adds globs after the globs of `per-file-severity`.
If the configuration [extends](index.md#extend) another file, these globs also follow the globs of that file.
So the globs of `extend-per-file-severity` win.

The value has the form of `per-file-severity`, and the default is an empty table.

```toml
[extend-per-file-severity]
"tests/*" = { sentence-length = "suggestion" }
```

## `min-severity`

This setting is the lowest severity that the output shows.
`--min-severity` of the command line replaces it.

The value is `"suggestion"`, `"warning"` or `"error"`, and the default is `"warning"`.

```toml
min-severity = "error"
```

`tersely check` uses the value of the configuration at the root for every file.
The language server uses the value of the configuration of each file.
