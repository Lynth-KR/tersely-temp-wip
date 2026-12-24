# Output and exit status

By default, `tersely check` and `tersely check-msg` print their findings on standard output, and their notes and errors on standard error.

## The findings

By default, the output is `path:line:column: severity: [Rule] message` for each finding.
The path is relative to the current folder, and the column is where the match or the sentence of the finding starts:

```text
demo.md:3:12: error: [modals] the modal verb "might": use "can" for a possibility and retain its condition, or ask for the condition if the code does not show it
demo.py:2:7: error: [british] the British spelling "colour": use the American spelling
demo.py:2:22: error: [one-sentence-per-line] two sentences on one line: start the second on a line of its own
demo.py:6:1: error: [suppression] tersely-ignore needs a reason of at least three words after a colon
demo.py:8:18: error: [phrasal-verbs] An idiomatic phrasal verb: 'leave out'. Use a verb with the exact meaning, such as omit or exclude.
```

## The formats

`--format NAME` chooses another format.

### `--format grouped`

This format prints the path of each file once, and below it one line for each finding, with its place, severity, rule and message.
A message that two or more findings of one file share appears in a note at the end of that file, such as `[1]`:

```text
demo.py
  2:9   error  sentence  [1]
  4:12  error  modals    the modal verb "might": use "can" for a possibility and retain its condition, or ask for the condition if the code does not show it
  7:9   error  sentence  [1]

  [1] sentence: the text does not end with a stop (".", "?", "!" or ":"): write a full sentence with a verb and a stop, mark code as code (a fence, or `::` in a docstring), or delete a comment that only repeats the code
```

The messages contain their fixes and repeat in a file, so the notes shorten the output.

### `--format json`

This format prints a JSON list with one object for each finding, with the keys `path`, `line`, `column`, `severity`, `rule` and `message`.
With no finding, it prints an empty list.

### `--format github`

This format prints a workflow command of GitHub Actions for each finding, so GitHub shows it as an annotation.
A `suggestion` is a `notice`, because GitHub has no annotation of that name.

### `--format sarif`

This format prints a SARIF 2.1.0 log, which the code scanning of GitHub and GitLab reads.
A `suggestion` is a `note`.

## Other options of the output

- `--min-severity LEVEL` shows the findings of that severity and above, in place of [`min-severity`](../configuration/severity.md#min-severity) of the configuration.
- `--statistics` prints the number of findings of each rule, the most frequent first, in place of the findings.
  With `--format json`, it prints a list of objects with the keys `rule`, `severity` and `count`.
- `--output-file PATH` writes the findings to the file at `PATH`.
  Without this option, Tersely writes them to standard output, or to standard error when `--fix` reads standard input.

## Severity

Each finding has the severity of its rule:

- An `error` sets the exit status 1.
- A `warning` appears in the output, but it does not change the exit status without `--max-warnings`.
- A `suggestion` marks a candidate, and the output hides it by default.

[Rules](../rules/index.md) lists the default severity of each rule, and [Settings of the severity](../configuration/severity.md) describes how to change it.

## Exit status

`check` and `check-msg` exit with one of these statuses:

- 0: no finding of the severity `error` remains.
- 1: a finding of the severity `error` remains, whether the output shows it or not.
- 2: the command failed, or the suppressions file records more errors than remain.

Two options change the status 1:

- `--max-warnings N` also exits 1 if more than `N` warnings remain, whether the output shows them or not.
- `--exit-zero` exits 0 whatever findings remain.

`--fix-dry-run`, `--comments-only` and `--same-structure` print no findings, and they exit 1 if there is a difference (see [Fixes](fixes.md) and [Commands](commands.md#comparison-with-head)).

The status is 2 in cases such as these:

- The configuration or the command line is wrong.
- A path that you name does not exist.
- The version of Tersely does not meet [`required-version`](../configuration/commands.md#required-version) of the configuration.
- The suppressions file is not valid (see [Suppressions file](suppressions-file.md)).
- A file has 4 GiB or more.
