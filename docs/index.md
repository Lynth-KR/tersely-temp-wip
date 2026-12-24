# Tersely

Tersely checks technical English for terse, unambiguous text in documents, code comments and commit messages.

```sh
uvx tersely check
```

The [README](../README.md) describes the requirements, and how to install the skills, the pre-commit hooks and the GitHub Action.

## Guides

- [Adopt Tersely in a project](guides/adopt.md) describes each step, from the first check to the audit of old comments.
- [Resolve a finding](guides/findings.md) describes the ways to resolve a finding.
- [Skills](guides/skills.md) describes how the five skills and their agents work.

## Concepts

- [Principles](concepts/principles.md) states what a comment contains and why.
- [How Tersely reads prose](concepts/prose.md) describes which text of a file is prose.

## Rules, settings and formats

- [Rules](rules/index.md) lists the rules, with a page for each.
- [Configuration](configuration/index.md) describes the configuration file, and lists the settings.
- [Doc comment formats](formats/index.md) lists the doc comment formats, such as Doxygen and JSDoc, and links to the page of each.

## Reference

- [Commands](reference/commands.md) describes the commands and their options.
- [Output and exit status](reference/output.md) describes the formats of the output and each exit status.
- [Fixes](reference/fixes.md) describes what `--fix` changes.
- [Directives](reference/directives.md) describes how to suppress a wrong finding.
- [Suppressions file](reference/suppressions-file.md) describes how to record the old errors of a project.
- [Files that Tersely reads](reference/files.md) lists the languages, and describes how Tersely determines the language of a file.
