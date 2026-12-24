# Suppressions file

A project that introduces Tersely to code with many errors can record them, as the bulk suppressions of ESLint do.
Then `check` reports only the new errors.

```sh
uvx tersely check --suppress-all
```

`--suppress-all` records the number of errors of each rule in each checked file, in `tersely-suppressions.json` at the root of the repository.
Commit that file with the code.

- `--suppress-rule RULES` records only these rules.
- `--suppressions-location PATH` names another file.

## The form of the file

The file maps each path to its rules, and each rule to its number of errors:

```json
{"a.py": {"modals": {"count": 2}}}
```

The file records only errors, so warnings and suggestions still show.
It also records no error of `suppression` or `unreadable`, because nothing can suppress these rules.

## New errors

If a file has no more errors of a rule than the suppressions file records, the output does not show them.
If the file has more, every error of that rule in that file shows, as in ESLint.

## Fixed errors

If a file has fewer errors of a rule than the suppressions file records, `check` prints the entries and exits 2.

- `--prune-suppressions` lowers each count to the errors that remain.
  It also drops each file that no check reads: a file that does not exist, that `exclude` names, or that Tersely does not read.
- `--pass-on-unpruned-suppressions` allows the check to continue.

These records stay as they are:

- With `--select`, the records of the rules that the check does not run
- The records of a file that Tersely cannot read, or whose syntax it cannot parse
