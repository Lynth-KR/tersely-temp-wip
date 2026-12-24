# Adopt Tersely in a project

This guide explains how to introduce Tersely to a project, at its start or later.
After that, the rules of Tersely are the rules of the comments and the documents of the project.
The steps assume a project with many old comments, and a new project skips the steps for old errors.

## 1. Look at the findings

Run the check on the whole repository:

```sh
uvx tersely check --statistics
uvx tersely check --min-severity suggestion
```

- `--statistics` prints the number of findings of each rule, so you see which rules the project breaks most.
- The output shows errors and warnings by default.
  A suggestion marks a candidate, and `--min-severity suggestion` shows it.
- `tersely rules RULE` explains a rule, with examples that it reports and examples that it does not.

## 2. Choose the settings

Write the settings in `.tersely.toml` at the root of the repository (see [Configuration](../configuration/index.md)).
Start with these keys:

- [`doc-formats`](../configuration/prose.md#doc-formats) names the doc format of each language, such as `cpp = "doxygen"` or `python = "google"`.
  `"none"` states that no doc tool reads the comments of a language.
  Without an entry, Tersely reads each comment of the language as a plain comment, also in Rust and Go.
  It then reads no docstring of Python.
  `--fix` then changes no file of the language.
- [`exclude`](../configuration/files.md#exclude) lists the files that the project does not write, such as vendored code and generated files.
  Tersely skips a Go file that has the line `// Code generated … DO NOT EDIT.` before its package clause, so such a file needs no entry.
- [`line-length`](../configuration/rules.md#line-length) is the width of the code formatter of the project, 120 by default.
- [`document-line-length`](../configuration/rules.md#document-line-length) is the width of the documents, if the project breaks their lines at a width.
  By default, each sentence of a Markdown or reStructuredText file occupies one line.
- [`line-tags`](../configuration/prose.md#line-tags) and [`paragraph-tags`](../configuration/prose.md#paragraph-tags) list the tags of plain comments, such as `@contract` or `Returns:`.
  The tags of a doc format belong in its table under [`doc-comments`](../configuration/prose.md#doc-comments), such as `[doc-comments.doxygen]`.
- [`block-ignores`](../configuration/prose.md#block-ignores) excludes the text of a license in comments (see [Skip a license notice](../configuration/prose.md#skip-a-license-notice)).
- [`terms`](../configuration/rules.md#terms) lists the names of the project, such as `row` in place of `record`.
- [`required-version`](../configuration/commands.md#required-version) states the version of Tersely that the project uses.

[`severity`](../configuration/severity.md#severity) and [`per-file-severity`](../configuration/severity.md#per-file-severity) lower a rule to `suggestion`, which the output hides by default.
So a project can adopt the rules one at a time.
Every rule applies, and no setting disables one.
Record the old errors in step 4.

## 3. Apply the safe fixes

```sh
uvx tersely check --fix
git diff
```

A safe fix changes only the blanks of comments (see [Fixes](../reference/fixes.md)).
Read the diff, and commit it on its own, so a review of a later change does not contain it.

## 4. Record the old errors

```sh
uvx tersely check --suppress-all
```

The check records the number of errors of each rule in each file in `tersely-suppressions.json`.
Commit the file.
The check then reports the errors of a rule in a file only when that file has more of them than the suppressions file records.
In that case, the output shows every error of that rule in that file, also the old ones.
Warnings still show, because the suppressions file records only errors.

When the number of errors of a file drops, the check stops with exit status 2.
Run `tersely check --prune-suppressions` then, and commit the file again (see [Suppressions file](../reference/suppressions-file.md)).

## 5. Check each commit and each pull request

Add the pre-commit hooks and the GitHub Action, as the [README](../../README.md#pre-commit) shows.
The hook `check` blocks a commit while an error remains in its files, and `check-msg` checks the commit message.
The Action shows each finding as an annotation of the pull request.
To fail a check on warnings too, run `tersely check --max-warnings 0` in CI.

Tersely checks neither the spelling nor the grammar.
Use [typos](https://github.com/crate-ci/typos) for the spelling and [Harper](https://github.com/Automattic/harper) for the grammar.
Add the hook of typos to `.pre-commit-config.yaml` too:

```yaml
  - repo: https://github.com/crate-ci/typos
    rev: v1.53.0
    hooks:
      - id: typos
```

## 6. Give the rules to the agents

Install the skills with `tersely init` (see [Skills](skills.md)).
If the project has its own rule documents for comments, import them in `AGENTS.md` or `CLAUDE.md` with `@`, or link to them.
The skills follow these documents, and without them they follow the defaults of Tersely.

An agent runs `tersely-review` right before each commit.
The skill ensures that the comments of each change follow the rules, so later commits add no old kind of comment.

## 7. Audit the old comments

Ask an agent to audit a folder or a set of files, and the agent runs [`tersely-audit`](skills.md#tersely-audit) with you.
One run covers about 1,000 lines of comments, so split a large project into several runs.
After each run, run `tersely check --prune-suppressions`, and commit the comments and the suppressions file.

[Resolve a finding](findings.md) describes how to resolve a single finding.
