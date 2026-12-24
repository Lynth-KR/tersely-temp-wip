# Configuration

This page describes where Tersely reads the settings of a project, and how one configuration inherits another.
[The settings](#the-settings) lists every setting with a link to its description.

## The configuration file

Write the settings in `.tersely.toml` at the root of the repository, with the keys at the top level:

```toml
exclude = ["vendor/*", "*.generated.py"]
line-length = 100

[severity]
sentence-length = "warning"

[doc-formats]
cpp = "doxygen"
python = "google"
```

If `.tersely.toml` does not exist, Tersely reads the same keys from `[tool.tersely]` in `pyproject.toml` at the root:

```toml
[tool.tersely]
exclude = ["vendor/*", "*.generated.py"]
line-length = 100

[tool.tersely.severity]
sentence-length = "warning"

[tool.tersely.doc-formats]
cpp = "doxygen"
python = "google"
```

If a folder contains `.tersely.toml`, Tersely does not read the `pyproject.toml` of that folder.
Outside a git repository, Tersely reads the settings from the nearest folder at or above the current folder that contains `.tersely.toml` or `pyproject.toml`.

A project needs no configuration, and a key that the configuration does not contain has its default.
An unknown key, a value of the wrong type, an invalid regular expression or an unknown rule ID is an error.
The command prints the error and exits with status 2.
The language server logs the error and reports no finding.

`tersely check --show-settings PATH` prints the settings of a file, and without a path it prints those of the root.
`--config PATH` and `--isolated` apply one configuration to every file (see [Commands](../reference/commands.md#settings)).
Only a file named `pyproject.toml` contains the settings in `[tool.tersely]`.

## The configuration of a folder

A folder below the root can contain its own configuration, as in ruff.
That configuration is `.tersely.toml`, or a `pyproject.toml` with a table `[tool.tersely]`.
Each file uses the configuration of the nearest folder at or above it, up to the root of the repository.

A configuration is self-contained, so it inherits no key from the folder above it.
[`extend`](#extend) inherits the settings of another file.

These parts of Tersely read the configuration at the root, also for a file of another folder:

- The commands `rules` and `check-msg`
- The [`min-severity`](severity.md#min-severity) of `check`

## `extend`

This setting is the path of another configuration file, relative to the folder of the configuration.
The configuration inherits the settings of that file, and overrides them key by key as ruff does.

The value is a string, and by default a configuration extends no file.

```toml
extend = "../.tersely.toml"
line-length = 100
```

A value or a list, such as `line-length` or `exclude`, replaces the one of that file.
The tables have rules of their own:

- `[doc-formats]`, `[rst]` and `[severity]` retain each key of that file that the configuration does not set.
- A table of `[doc-comments]` retains each list of that file that the configuration does not set.
- `[per-file-severity]`, `[associations]` and `[terms]` replace the table of that file.
- `[extend-per-file-severity]` and `[extend-associations]` add their globs to the table of that file.

Two things of that file stay as they are:

- Its globs match the path from its own folder.
- Its [`required-version`](commands.md#required-version) still applies, so the version of Tersely must meet the condition of each file.

## The settings

[Files](files.md) describes the settings that select the files and their languages:

- [`exclude`](files.md#exclude) lists the files that the check skips.
- [`associations`](files.md#associations) sets the language of the files that a glob matches.
- [`extend-associations`](files.md#extend-associations) adds globs to `associations`.

[Severity](severity.md) describes the settings of the severity:

- [`severity`](severity.md#severity) replaces the default severity of a rule.
- [`per-file-severity`](severity.md#per-file-severity) sets the severity of a rule in the files that a glob matches.
- [`extend-per-file-severity`](severity.md#extend-per-file-severity) adds globs to `per-file-severity`.
- [`min-severity`](severity.md#min-severity) sets the lowest severity that the output shows.

[Prose](prose.md) describes the settings that determine which text is prose:

- [`doc-formats`](prose.md#doc-formats) names the doc format of each language.
- [`doc-comments`](prose.md#doc-comments) adds the tags of the project to a doc format.
- [`rst`](prose.md#rst) sets the default role of reStructuredText.
- [`line-tags`](prose.md#line-tags) lists the tags whose text is not prose.
- [`paragraph-tags`](prose.md#paragraph-tags) lists the tags whose text is prose.
- [`block-ignores`](prose.md#block-ignores) excludes whole comments and whole lines from the rules of prose.
- [`token-ignores`](prose.md#token-ignores) excludes a part of a line from the rules of prose.

[Rules](rules.md) describes the settings of single rules:

- [`line-length`](rules.md#line-length) sets the width of a comment.
- [`document-line-length`](rules.md#document-line-length) sets the width of a document.
- [`fragment-words`](rules.md#fragment-words) limits the length of the phrases that `fragment` reports.
- [`lowercase-words`](rules.md#lowercase-words) lists the words that can start a sentence in small letters.
- [`terms`](rules.md#terms) names the terms of the project.

[Commands](commands.md) describes the settings of the commands:

- [`required-version`](commands.md#required-version) states which versions of Tersely the project accepts.
- [`trailers`](commands.md#trailers) lists the trailers that `check-msg` does not check.
- [`diff-algorithm`](commands.md#diff-algorithm) chooses the algorithm of the diffs.
