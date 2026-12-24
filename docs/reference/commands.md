<!-- `UPDATE_GENERATED=1 cargo test --bin tersely` writes this page from the help of the commands. Do not edit it. -->

# Commands

## `tersely check`

Check the comments of code files, the Markdown files and the reStructuredText files.
Without a path, it checks the current folder.
In a git repository, a folder yields the files that git tracks or lists as new.
The check reads a file that you name even if git ignores it, unless `exclude` of the configuration names it.

```text
tersely check [OPTIONS] [PATHS]...
```

- `[PATHS]...`: Check these files and folders, or standard input for the path `-` with `--stdin-filename`.

### Files

See [Files that Tersely reads](files.md).

- `--exclude <GLOB>`: Skip the files that this glob matches, in addition to `exclude` of the configuration.
- `--stdin-filename <PATH>`: With the path `-`, check standard input as this file.
  The name determines the language, the settings and the path in the output.
- `--no-warn-ignored`: Print no note about a named file that the check skips, or about an empty list of files.
- `--show-files`: Print the files that the check reads, and check nothing.

### Rules

See [Rules](../rules/index.md) and [Directives](directives.md).

- `--select <RULES>`: Check only these rules, which commas separate.
  The findings of `suppression` and `unreadable` still show.
- `--ignore-directives`: Disable every directive of Tersely, and report no finding about a directive.

### Fixes

See [Fixes](fixes.md).

- `--fix`: Apply the safe fixes, which change only blanks, and write the files.
- `--unsafe-fixes`: With `--fix` or `--fix-dry-run`, also apply the unsafe fixes, which change words or delete an empty comment.
- `--fix-dry-run`: Print the changes of the fixes as a diff, and change no file.
  The exit status is 1 if there is a change.

### Suppressions file

See [Suppressions file](suppressions-file.md).

- `--suppress-all`: Record every error of the checked files in the suppressions file.
- `--suppress-rule <RULES>`: Record only the errors of these rules, which commas separate.
- `--prune-suppressions`: Lower each count of the suppressions file to the errors that remain.
- `--suppressions-location <PATH>`: Use the suppressions file at this path, in place of `tersely-suppressions.json` at the root.
- `--pass-on-unpruned-suppressions`: Do not exit 2 if the suppressions file records more errors than remain.

### Comparison with HEAD

- `--comments-only`: Check that the working tree differs from `HEAD` only in comments.
  It runs no rule, prints each place that differs in more than comments, and exits 1 if there is one.
  A docstring counts as a comment.
  A new file, a deleted file and a changed file whose comments Tersely does not read are such places.
  Without a path, it compares the whole repository.
- `--same-structure`: Check that the Markdown files of the working tree differ from `HEAD` only in prose.
  It runs no rule, prints each place that differs in more than prose, and exits 1 if there is one.
  Blocks, code, the targets of links, HTML and hard line breaks are not prose.
  A new file and a deleted file are such places.
  Without a path, it compares the whole repository.

### Settings

See [Configuration](../configuration/index.md).

- `--show-settings`: Print the settings as JSON, and check nothing.
  With the path of a file, it prints the settings of that file.
- `--diff-algorithm <ALGORITHM>`: Use this algorithm for the diffs, in place of `diff-algorithm` of the configuration.
  The values are `myers`, `minimal`, `patience`, `histogram`.
- `--config <PATH>`: Read the settings from this file, in place of the configuration of the project.
- `--isolated`: Use the default settings, and read no configuration and no `.vscode/settings.json`.

### Output

See [Output and exit status](output.md).

- `--min-severity <LEVEL>`: Show the findings of this severity and above.
  The values are `suggestion`, `warning`, `error`.
- `--format <FORMAT>`: Print the findings in this format.
  The values are `text`, `grouped`, `json`, `github`, `sarif`.
  The default is `text`.
- `--statistics`: Print the number of findings of each rule, in place of the findings.
- `--output-file <PATH>`: Write the findings to this file, in place of standard output.
- `--max-warnings <N>`: Exit 1 if more than this number of warnings remain.
- `--exit-zero`: Exit 0 whatever findings remain.

## `tersely check-msg`

Check a commit message.
It skips a line that starts with `#`, the text after a scissors line, and a type prefix such as `fix:`.
It also skips the known trailers of the last paragraph, to which the setting `trailers` adds others.
It reads no directive.

```text
tersely check-msg [OPTIONS] <FILE>
```

- `<FILE>`: Check the commit message in this file.

These options work as in [`tersely check`](#tersely-check): `--min-severity <LEVEL>`, `--format <FORMAT>`, `--statistics`, `--output-file <PATH>`, `--max-warnings <N>`, `--exit-zero`, `--config <PATH>`, `--isolated`.

## `tersely rules`

List the rules with their severities, or print the explanation of each rule that you name.
The severity is the one that `severity` of the configuration sets, not the one of `per-file-severity`.

```text
tersely rules [OPTIONS] [RULE]...
```

- `[RULE]...`: Explain these rules, with examples.

These options work as in [`tersely check`](#tersely-check): `--config <PATH>`, `--isolated`.

## `tersely init`

Install the skills and the agents of Tersely into `.claude/` and `.agents/` of a project.

```text
tersely init [OPTIONS]
```

- `--dir <DIR>`: Write to the project in this folder.
  The default is `.`.
- `--target <TARGET>`: Install for Claude Code (`claude`), for Antigravity (`agy`) or for both (`all`).
  The values are `claude`, `agy`, `all`.
  The default is `all`.
- `--force`: Overwrite the files that exist.

## `tersely deletions`

Show each comment block that the worktrees changed against a commit.
The skill `tersely-audit` uses it to compare the work of its deleters.
The output shows each old block with a column for each worktree, where `-` marks a removed or rewritten line.
Below it, the output shows the block that each worktree leaves.
The header of that block lists each added word, such as `+callee`.
A line with `~` shows a sentence that the old block does not contain word for word.

```text
tersely deletions [OPTIONS] <BASE> <WORKTREE>...
```

- `<BASE>`: Compare the worktrees with this commit.
- `<WORKTREE>...`: Compare these worktrees, which the output names with the letters from `A`.

These options work as in [`tersely check`](#tersely-check): `--diff-algorithm <ALGORITHM>`.

## `tersely lsp`

Run the language server over standard input and standard output.

```text
tersely lsp [OPTIONS]
```

These options work as in [`tersely check`](#tersely-check): `--config <PATH>`, `--isolated`.
