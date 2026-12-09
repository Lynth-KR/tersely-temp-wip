# The command line

This page describes the commands of Tersely and their output.
It also describes the three ways to clear a finding: a fix, a directive and the suppressions file.

## Commands

```sh
uvx tersely check
uvx tersely rules
uvx tersely check-msg .git/COMMIT_EDITMSG
```

- `check` checks the comments of the code files and the Markdown files (`*.md`, `*.markdown`) and the reStructuredText files (`*.rst`) under the paths that you name.
  - Without a path, it checks the current folder.
  - In a git repository, a folder yields the files that git tracks or lists as new.
    Outside one, a folder yields the files under it, except those in a folder whose name starts with a dot.
    Tersely does not enter a symbolic link to a folder.
    A folder yields only the files that `exclude` does not name and that Tersely reads.
  - `check` checks a file that you name, even if git ignores it or it is outside the repository.
    If `exclude` names it, or Tersely does not read its kind, `check` skips it and prints a note.
  - If no file is left to check, `check` prints a note and exits 0.
  - `-` checks standard input as the file that `--stdin-filename PATH` names.
    The name sets the kind of the text, the globs of the configuration that apply, and the path in the output.
  - It checks every line of these files.
    A file of 4 GiB or more is an error, because Tersely keeps the place of each byte in 32 bits.
  - `--exclude GLOB` skips the files that the glob names, in addition to `exclude` of the configuration.
  - `--select RULES` checks only these rules, and `--fix` fixes only their findings.
    It takes rule IDs that commas separate, and it can repeat.
    The output and the exit status hold the findings of these rules and no others, and no rule changes its severity.
    A directive that Tersely cannot read is a `Suppression` finding, and `--select` does not hide it.
  - `--no-warn-ignored` prints no note for a named file that the check skips, and no note when it has no file to check.
    The check skips a file that the configuration excludes, or a file of a kind that Tersely does not read.
    The pre-commit hook uses this option.
  - `--ignore-directives` makes every Tersely directive suppress nothing (see [Inline suppression](#inline-suppression)).
  - `--suppress-all`, `--suppress-rule`, `--prune-suppressions`, `--suppressions-location` and `--pass-on-unpruned-suppressions` manage the suppressions file (see [Suppressions file](#suppressions-file)).
  - `--fix` fixes the findings that a safe fix covers, and writes the files (see [Fixes](#fixes)).
    `--unsafe-fixes` adds the fixes that change words.
    `--fix` changes no reStructuredText file.
    `--fix-dry-run` prints the changes of the fixes as a unified diff, changes no file, and exits 1 if there is a change.
  - `--diff-algorithm NAME` diffs with `myers`, `minimal`, `patience` or `histogram`, in place of the `diff-algorithm` of the configuration (see [Configuration](configuration.md#settings)).
    `--fix-dry-run`, `--comments-only` and `--same-structure` use it.
  - `--min-severity`, `--format`, `--statistics`, `--output-file`, `--max-warnings` and `--exit-zero` set the output and the exit status (see [Severity and exit status](#severity-and-exit-status) and [What a finding looks like](#what-a-finding-looks-like)).
  - `--config PATH` reads the settings from the file at `PATH`, in place of the configuration of the repository.
    A file named `pyproject.toml` holds them in `[tool.tersely]`, and any other file holds them at its top level.
    `--isolated` reads no configuration, and uses the default settings.
  - `--show-settings` prints the settings that the check uses, after the options of the command line, as JSON, and checks nothing.
    With a path, it prints the settings of that file.
    `--show-files` prints the files that the check reads, and checks nothing.
  - `--comments-only` checks no rule.
    It compares the files of the working tree with `HEAD`, and prints each place where they differ in more than comments.
    It compares the tokens of Python and of the languages that Tersely reads with tree-sitter.
    So a docstring counts as a comment, and a change in the blank space of code does not count.
    It compares the lines of the other kinds.
    The repository is the one that holds the first path, or the current folder, and the paths limit the files.
    A new file, a deleted file, and a changed file whose comments Tersely does not read, such as Markdown, count as such a place.
    It exits 1 if it finds a place, and 0 otherwise.
    It does not go with `-`, the fixes, the options that write the suppressions file, `--show-settings` or `--show-files`.
  - `--same-structure` checks no rule.
    It compares the Markdown files of the working tree with `HEAD`, and prints each place where they differ in more than prose.
    The structure holds each block with its kind and its depth, and the text of each block of code or HTML.
    It also holds inline code, the targets of links and images, inline HTML and hard line breaks.
    Each of these can move within its block.
    Plain text, emphasis, the text of a link and soft line breaks are prose.
    A new or a deleted Markdown file counts as such a place.
    The check skips every file of another kind, a reStructuredText file too.
    The repository and the paths work as for `--comments-only`, and so do the exit status and the options that it does not go with.
    It does not go with `--comments-only` either.
- `rules` prints each rule ID with its severity and a description.
  `rules RULE...` explains each rule that you name: its kind, its severity, examples that it reports and examples that it does not, and the remedy.
  It also says whether a fix covers the rule.
  `rules`, `check` and `check-msg` take `--config PATH` and `--isolated`.
  The severity is the one that the configuration gives (see [Configuration](configuration.md#settings)), and a changed severity shows its default.
  It shows the `severity` of the project, not the `per-file-severity`.
- `init` copies the skills and the agents into a project, in `.claude/skills/` and `.claude/agents/`.
  Claude Code reads them in the running session.
  The agent files hold no model, because a skill asks you for the models when it starts its agents.
  `init` does not overwrite a file that exists, unless you pass `--force`, and `--dir` sets the project folder.
  Tersely 0.0.3 and earlier had one skill, `tersely`, and the reviewer `comment-reviewer`.
  If the project still holds them, `init` tells you to delete them.
- `deletions BASE WORKTREE...` prints each comment block that the worktrees changed against the commit `BASE`, for the deleters of `tersely-audit`.
  It takes `--diff-algorithm NAME` as `check` does.
  It names the worktrees with the letters from A, in the order that you give them.
  Each block gets an ID, such as `D1`, with its file and its lines in `BASE`.
  It shows the old block with a column for each worktree, where `-` marks a line that the worktree removed or rewrote.
  Then it shows the whole block that each worktree leaves, `(deleted)` if no line stays, or `(unchanged)`.
  A deleter only deletes, so the header of a new block lists each word that the old block does not hold, such as `new (B): +callee +frees`.
  It lists a word once, in the order of the new block, and case does not count.
  Below the new block, a line with `~` gives each sentence that the old block does not hold word for word.
  Case and punctuation count, and a run of spaces and line breaks counts as one space.
  An example is the rest of a sentence after a partial deletion.
  The last line counts the blocks with such sentences for each worktree.
  The code around a block stays the same in a deletion, so it marks where the new block starts and ends.
  It lists each changed file whose comments Tersely does not read, because only `git diff` shows it.
- `check-msg` checks a commit message file with the rules of prose.
  It ignores lines that start with `#`, the text after a scissors line, and a type prefix such as `fix:` on the first line.
  In the last paragraph, it skips a line if git reports the line as a trailer and the key is in the list below.
  The rules check a line such as `Reason: this should never happen.`, because `Reason` is not in the list.
  A finding has the line and the column of the file, as if the skipped text were still there.
  The settings and the options of the output apply as they do to `check`.

The list of trailer keys has these entries:

- Each key that ends in `-by`, such as `Signed-off-by` or `Co-authored-by`.
- The keys `Change-Id`, `Fixes`, `Closes`, `Resolves`, `Refs`, `See-also`, `Cc`, `Bug`, `Link`, `Issue` and `Ticket`.
- The keys in `trailers` of the configuration (see [Configuration](configuration.md#settings)).

Without a configuration, only the first two entries apply.

## What a finding looks like

By default, `tersely check` prints `path:line:column: severity: [Rule] message` for each finding, on standard output.
The path is relative to the current folder:

```text
demo.md:3:12: error: [Modals] the modal verb "might": use "can" for a possibility, or state its condition with "if"
demo.md:3:18: warning: [PassiveVoice] Passive voice. If the code shows the actor and the actor matters, name it in the active voice. Otherwise keep it.
demo.py:2:7: error: [British] the British spelling "colour": use the American spelling
demo.py:2:22: error: [OneSentencePerLine] two sentences on one line: start the second on a line of its own
demo.py:6:1: error: [Suppression] tersely: ignore needs a reason of at least three words
demo.py:8:17: error: [PhrasalVerbs] An idiomatic phrasal verb: 'leave out'. Use the one verb that states the action.
```

Each finding has the column where its match or its sentence starts.

- `--format grouped` prints the path of each file once, and below it one line for each finding, with its place, severity, rule and message.
  A message that two or more findings of one file share goes to a note at the end of that file, such as `[1]`.
  The messages hold their fixes and repeat in a file, so the notes make the output shorter.
  The block of one file still holds each of its messages.
  The grouped formats of ruff and ESLint have no such notes.

  ```text
  demo.py
    2:9   error  Sentence  [1]
    4:12  error  Modals    the modal verb "might": use "can" for a possibility and keep its condition, or ask for the condition if the code does not show it
    7:9   error  Sentence  [1]

    [1] Sentence: the text does not end with a stop (".", "?", "!" or ":"): write a full sentence with a verb and a stop, mark code as code (a fence, or `::` in a docstring), or delete a comment that only repeats the code
  ```

- `--format json` prints a JSON list with one object for each finding, with the keys `path`, `line`, `column`, `severity`, `rule` and `message`.
  With no finding, it prints an empty list.
- `--format github` prints a workflow command of GitHub Actions for each finding, so GitHub shows it as an annotation.
  A `suggestion` is a `notice`, because GitHub has no annotation of that name.
- `--format sarif` prints a SARIF 2.1.0 log, which the code scanning of GitHub and GitLab reads.
  A `suggestion` is a `note`.
- `--statistics` prints the number of findings of each rule, the most frequent first, in place of the findings.
  With `--format json`, it prints a list of objects with the keys `rule`, `severity` and `count`.
- `--output-file PATH` writes the output to the file at `PATH` in place of standard output.

Notes and errors go to standard error.

## Severity and exit status

Each rule has a severity: `suggestion`, `warning` or `error`.

- A structural rule is an `error`.
  A rule of prose has its own level (see [Rules of prose](rules.md#rules-of-prose)).
- `severity` in the configuration changes the severity of a rule, and `per-file-severity` changes it for the files of a glob (see [Configuration](configuration.md#settings)).
  No setting disables a rule: the lowest severity is `suggestion`.
- The output shows the findings of the severity `min-severity` and above.
  `min-severity` of the configuration sets it, `--min-severity` overrides it, and the default is `warning`.
- `check` and `check-msg` exit 1 if a finding of the severity `error` remains, whether the output shows it or not.
  A `warning` or a `suggestion` does not change the exit status, unless the number of warnings passes `--max-warnings N`.
  `--exit-zero` makes them exit 0 whatever findings remain.
- They exit 2 in these cases:
  - A path, the configuration or the command line is wrong.
  - The version of Tersely does not meet `required-version` of the configuration.
  - A rule of prose does not compile.
  - The suppressions file is not valid, or it records more errors than remain (see [Suppressions file](#suppressions-file)).
  - A path that you name does not exist.
- Otherwise, they exit 0.

## Fixes

A safe fix changes only the spaces and the line breaks of comments and of Markdown, so the meaning stays.
An unsafe fix changes words.

| Rule | Fix |
|---|---|
| `LineBreak`, `OneSentencePerLine`, `LineLength` | Safe. Tersely writes the run of comment lines, or the paragraph of Markdown, again, with one sentence on a line. A line breaks only where the next word, or the next span in backticks, does not fit. In Markdown without `markdown-line-length`, each sentence takes one line |
| `OneSentencePerLine` in Markdown where `LineBreak` is off | Safe. Tersely starts each sentence that shares a line on a line of its own, and it joins no line |
| `Terms` | Unsafe. Tersely puts the term of the project in place of another name, in the case of the first letter of that name |

- A reflow takes these:
  - A run of full-line comments of one line marker, such as `//`, `##` or `#`.
  - A paragraph of a block comment.
  - A paragraph of a docstring.
  An item of a list keeps its marker, and its other lines take the indent of its text.
  The text of a tag paragraph keeps the head of its tag, such as `@param mode`, and its other lines keep their indent.
- A reflow leaves a run as it is if the run holds a linter exception, a Tersely directive or a banner.
  It also leaves a run that holds a line that a tool reads, or a line that looks like code.
  It also leaves a comment after code, and a docstring whose closing quotes do not fit on the last line.
- A reflow leaves a paragraph that does not end with a stop, because its lines need not be one sentence.
  An example is a list of commands.
  `Sentence` reports that paragraph, and `LineBreak` does not.
- A reflow writes a run only if the words of the run stay the same, in the same order.
- Where `OneSentencePerLine` is off, by a directive or by the configuration, a reflow keeps the sentences that share a line.
  It still joins the lines of a sentence, because a line break inside a sentence is no part of its text.
- In Markdown, a reflow takes a paragraph, a list item or a quote.
  It leaves one that holds a hard line break, with two spaces or a backslash at the end of a line.
  It also leaves one with a directive after the text of a line, because the directive applies to that line.
  `LineBreak` still reports such a line, so its author joins or breaks it by hand.
  It also leaves one where a directive suppresses `LineBreak`, and there the fix only splits a line that `OneSentencePerLine` reports.
- In Markdown, the new line of a sentence takes the `>` of a quote, and an indent in place of a list marker.
  A paragraph stays as it is if a new line of the reflow opens another block, such as a sentence that starts with `- `.
- The fixes run in rounds, until a round changes nothing, at most 10 times.
- A file keeps its line endings.
- With standard input, `--fix` writes the fixed text to standard output, and the findings go to standard error.
- `--unsafe-fixes` needs `--fix` or `--fix-dry-run`.
- The findings that remain after the fixes are the output, and they set the exit status.

## Inline suppression

If a finding is wrong, suppress it with a directive.
In a code file, a directive is a comment, in any comment syntax that Tersely reads:

```python
x = f(a)  # tersely: ignore[Modals] the sample quotes a style guide
# tersely: ignore-next-line[Modals, Semicolon] the next line quotes a style guide
# tersely: off[British] this block quotes a document in British English
# tersely: on
```

In a Markdown file, a directive is an HTML comment outside code.
It stands on a line of its own, or after the text of a line:

```markdown
<!-- tersely: ignore-next-line[Modals] the next line quotes a style guide -->
You should restart the server.
Then you should clear the cache. <!-- tersely: ignore[Modals] the line quotes a style guide -->
```

A directive on a line of its own is a block, so inside a paragraph, a list or a quote it splits that block.
A directive after the text of a line suppresses the rules on that line, and it splits no block.
On a line that ends with a hard line break, the two spaces or the backslash come after the directive.

- `ignore[Rule, Rule] <reason>` suppresses the rules on the line of the directive.
- `ignore-next-line[Rule, Rule] <reason>` suppresses the rules on the next line.
- `off[Rule, Rule] <reason>` suppresses the rules from its line to the line of the next `on`.
- `on` closes each open `off`.
- `ignore-file[Rule, Rule] <reason>` suppresses the rules in the whole file, wherever the directive is.
- The rule list can name each structural rule and each rule of prose.
- A directive needs a rule list and a reason of at least three words.
  No form disables every rule.
- An empty rule list, an unknown rule and a missing reason are `Suppression` findings.
  An `on` with no `off`, and an `off` with no `on` before the end of the file, are `Suppression` findings too.
  An invalid directive suppresses nothing.
- A rule of a directive that suppresses no finding is an `UnusedSuppression` finding, a `warning` by default.
  With `--select`, a directive that names a rule that the check did not run gets no such finding.
- The prose rules skip a directive, and a directive is not a linter exception.
- Directives work in every mode.
  `check --ignore-directives` makes every directive suppress nothing, and Tersely does not judge the directives.

## Suppressions file

A project that brings Tersely into code with many errors can record them, as the bulk suppressions of ESLint do.
Then `check` reports only the new errors.

```sh
uvx tersely check --suppress-all
```

- `--suppress-all` records the number of errors of each rule in each checked file, in `tersely-suppressions.json` at the root of the repository.
  `--suppress-rule RULES` records only these rules.
  `--suppressions-location PATH` names another file.
- The file maps each path to its rules, such as `{"a.py": {"Modals": {"count": 2}}}`.
  Commit it with the code.
- A file and a rule with no more errors than the file records lose those errors from the output.
  With more errors than the file records, every error of that rule in that file shows, as in ESLint.
- If a file and a rule have fewer errors than the file records, `check` prints the entries and exits 2.
  `--prune-suppressions` lowers each count to the errors that remain.
  It also drops each file that no check reads: a file that does not exist, that `exclude` names, or that Tersely does not read.
  `--pass-on-unpruned-suppressions` lets the check continue.
- The file records only errors, so warnings and suggestions still show.
