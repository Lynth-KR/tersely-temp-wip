# Settings of the files

These settings select the files that Tersely checks and the language of each file.
Every glob of these settings matches the path from the folder of the configuration file that contains it, and `*` also matches `/`.

## `exclude`

This setting lists the files that `tersely check` skips for every rule.
Each `--exclude` glob of the command line adds to the list, and it matches the path from the root of the project.

The value is a list of globs, and the default is an empty list.

```toml
exclude = ["vendor/*", "*.generated.py"]
```

## `associations`

This setting sets the language of the files that a glob matches.
Tersely reads such a file as a file of that language.

The value is a table from a glob to a language identifier, and the default is an empty table.
[Files that Tersely reads](../reference/files.md) lists the identifiers, and an unknown identifier is an error.

```toml
[associations]
"*.md.ko" = "markdown"
"*.inc" = "cpp"
```

If two globs match one file, the first glob decides.
The globs of `exclude` and `per-file-severity` still match the real path.

## `extend-associations`

This setting adds globs before the globs of `associations`.
If the configuration [extends](index.md#extend) another file, these globs also precede the globs of that file.
So the globs of `extend-associations` win.

The value has the form of `associations`, and the default is an empty table.

```toml
[extend-associations]
"legacy/*.h" = "c"
```
