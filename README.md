<h1>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/Lynth-KR/tersely/main/assets/banner-dark.svg">
    <img alt="Tersely." src="https://raw.githubusercontent.com/Lynth-KR/tersely/main/assets/banner-light.svg">
  </picture>
</h1>

Tersely checks technical English for terse, unambiguous text in documents, code comments and commit messages.
The [principles](https://github.com/Lynth-KR/tersely/blob/main/docs/concepts/principles.md) state what a comment contains and why, and each part of Tersely serves them.
Tersely has five parts:

- The **rules of prose** are in `src/prose/rules/files/`.
  They flag phrasal verbs, passive voice, contractions, ambiguity, names of code, wordy phrases and the habits of generated text.
- **`tersely check`** is the linter.
  It checks the comments of code files, the Markdown files and the reStructuredText files under one configuration.
  Each finding has a rule ID and a severity, and a directive can suppress it.
- **Skills and agents** (`ai/`): five skills instruct an agent how to review comments, audit comments, find missing rationales and polish Markdown documents.
  `tersely-review` reviews the comments of a change right before its commit, and `tersely-audit` audits the comments of existing code with you.
  `tersely-find-rationale` investigates and resolves `needs-rationale` lines with you.
  `tersely-doc-review` reviews Markdown changes before a commit, and `tersely-doc-audit` polishes existing Markdown documents with you.
- The **pre-commit hook** blocks a commit while an error remains in its files.
- **`tersely check-msg`** checks the prose of a commit message.

To adopt Tersely in a project, follow the [guide](https://github.com/Lynth-KR/tersely/blob/main/docs/guides/adopt.md).

## Requirements

- `uv`, for `uvx tersely`, or pip.
- git, for `git interpret-trailers` in `check-msg`, and for the worktrees of `tersely-review`.
  In a git repository, `tersely check` also obtains the files of a folder from git, so `.gitignore` applies.
- A wheel of Tersely for your platform: Linux (glibc), macOS 13 or later, or Windows, on x86-64 or ARM64.
  The wheel contains one binary, so you install nothing else.
  On another platform, pip builds Tersely from the sdist, which needs Rust.

## Which setup to use

<!-- tersely-off[table]: each row contains one value in each column for reference. -->
| You want | Use |
|---|---|
| The skills and the agents in Claude Code, Antigravity and Orca | [`tersely init`](#tersely-init) |
| A check on each commit | [pre-commit](#pre-commit) |
| A check on each pull request | [GitHub Action](#github-action) |
| A check that you run by hand | [CLI](#cli) |

<!-- tersely-on -->

## Setups

The skills and the agents run in Claude Code, Antigravity and Orca.
Other platforms are untested, and a contribution that adds one is welcome.

### tersely init

`tersely init` copies the skills and the agents into `.claude/` and `.agents/` (`skills/` and `agents/` under each):

```sh
uvx tersely init
```

Pass `--target claude` or `--target agy` to install only one platform layout.
`tersely init` does not overwrite a file that exists, unless you pass `--force`.

### pre-commit

```yaml
repos:
  - repo: https://github.com/Lynth-KR/tersely-pre-commit
    rev: v0.0.5
    hooks:
      - id: check
      - id: check-msg
        stages: [commit-msg]
```

The hooks are in their own repository, which installs the wheel of Tersely from PyPI, so a hook needs no Rust.
Install both hook types:

```sh
pre-commit install
pre-commit install --hook-type commit-msg
```

`check` checks every line of the comments and the Markdown of the files that pre-commit passes to it.
It blocks the commit while an error remains in these files.
It skips the files that Tersely does not read or that the configuration excludes, and prints no note for them.
An error that the suppressions file records does not count (see [Suppressions file](https://github.com/Lynth-KR/tersely/blob/main/docs/reference/suppressions-file.md)).

### GitHub Action

```yaml
- uses: Lynth-KR/tersely@v0.0.5
  with:
    min-severity: warning
```

The action runs `tersely check --format github`, so each finding is an annotation of the pull request.
It installs the release of Tersely of its own version from PyPI, so use it at a release tag.
The inputs are `min-severity` (default `warning`) and `paths` (default: the repository).
Only a finding of the severity `error` fails the check.

### CLI

```sh
uvx tersely check
uvx tersely check --fix
uvx tersely rules passive-voice
uvx tersely check-msg .git/COMMIT_EDITMSG
```

`tersely check` checks the comments, the Markdown files and the reStructuredText files under the paths that you name, or under the current folder.
It prints each finding as `path:line:column: severity: [Rule] message`, and it exits 1 while an error remains:

```text
demo.md:3:12: error: [modals] the modal verb "might": use "can" for a possibility and retain its condition, or ask for the condition if the code does not show it
demo.py:2:22: error: [one-sentence-per-line] two sentences on one line: start the second on a line of its own
```

`--fix` writes the blank after the marker of a comment and after the colon of an annotation, such as `TODO:`.
`tersely rules RULE` explains a rule with examples.

## The skills

At its first run in a session, a skill with agents asks you which model and which effort they use.
A manager agent runs on the model of the main agent, so the skill does not ask about it.

- With `tersely-review`, editor agents edit the comments of a change right before its commit, and the main agent judges each hunk.
- With `tersely-audit`, the main agent audits about 1,000 lines of comments of existing code with you, in four stages, and it never commits.
- With `tersely-find-rationale`, the agent investigates the reasons of `needs-rationale` lines in code, commit history and upstream sources, then resolves what remains with you.
- With `tersely-doc-review` and `tersely-doc-audit`, rewriter agents polish the prose of Markdown documents, and they retain each claim and the structure.

## Documentation

[The documentation](https://github.com/Lynth-KR/tersely/blob/main/docs/index.md) contains these parts:

- The guides describe how to [adopt Tersely in a project](https://github.com/Lynth-KR/tersely/blob/main/docs/guides/adopt.md), how to [resolve a finding](https://github.com/Lynth-KR/tersely/blob/main/docs/guides/findings.md) and how the [skills](https://github.com/Lynth-KR/tersely/blob/main/docs/guides/skills.md) work.
- The concepts are the [principles](https://github.com/Lynth-KR/tersely/blob/main/docs/concepts/principles.md) and [how Tersely reads prose](https://github.com/Lynth-KR/tersely/blob/main/docs/concepts/prose.md).
- [Rules](https://github.com/Lynth-KR/tersely/blob/main/docs/rules/index.md) contains a page for each rule.
- [Configuration](https://github.com/Lynth-KR/tersely/blob/main/docs/configuration/index.md) describes each setting.
- [Doc comment formats](https://github.com/Lynth-KR/tersely/blob/main/docs/formats/index.md) lists the doc comment formats, such as Doxygen and JSDoc, and links to the page of each.
- The reference describes the [commands](https://github.com/Lynth-KR/tersely/blob/main/docs/reference/commands.md), the [output and the exit status](https://github.com/Lynth-KR/tersely/blob/main/docs/reference/output.md), the [fixes](https://github.com/Lynth-KR/tersely/blob/main/docs/reference/fixes.md) and the [directives](https://github.com/Lynth-KR/tersely/blob/main/docs/reference/directives.md).
  It also describes the [suppressions file](https://github.com/Lynth-KR/tersely/blob/main/docs/reference/suppressions-file.md) and the [files that Tersely reads](https://github.com/Lynth-KR/tersely/blob/main/docs/reference/files.md).

To contribute, read [`CONTRIBUTING.md`](https://github.com/Lynth-KR/tersely/blob/main/CONTRIBUTING.md).
