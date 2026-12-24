# Skills

[`tersely init`](../reference/commands.md#tersely-init) installs five skills for an agent in Claude Code, Antigravity or Orca:

- [`tersely-review`](#tersely-review) reviews the comments of a change before its commit.
- [`tersely-audit`](#tersely-audit) cleans the comments of existing code.
- [`tersely-find-rationale`](#tersely-find-rationale) finds the missing reasons of code.
- [`tersely-doc-review`](#tersely-doc-review) polishes the Markdown of a change before its commit.
- [`tersely-doc-audit`](#tersely-doc-audit) polishes existing Markdown documents.

## What the skills share

- At its first run in a session, a skill with subagents asks you which models they use.
- A skill follows the rule documents that `AGENTS.md` or `CLAUDE.md` names, and otherwise the defaults of Tersely.

## `tersely-review`

Let the agent run this skill right before each commit.
It deletes the comments that only repeat the code, and it rewrites the others by the rules.
It retains each reason, constraint, warning and outside fact.

It asks you for the reason of changed code if no comment and no change states it.
It also asks you before it deletes a comment that a convention of the language or the project can require.

## `tersely-audit`

Ask the agent to audit files or folders.
The code stays as it is, and one run covers about 1,000 lines of comments.
The skill refuses a larger run, and a run while you are away.
It never commits.

You take part in these steps:

1. You choose one name for each thing, and the agent writes the other names to [`terms`](../configuration/rules.md#terms).
2. Two agents propose deletions on their own, and you decide each one.
   If you delegate the clear ones, you decide only those that depend on a convention.
3. Other agents rewrite the comments that break a rule.
   You decide each comment that the code contradicts, and each fact that the code does not show.

At the end, `tersely check` reports no error, and [`--comments-only`](../reference/commands.md#comparison-with-head) shows that no code changed.
With a fixed line, the agent marks non-obvious code whose reason no comment states.
[`needs-rationale`](../rules/needs-rationale.md) reports that line.
The folder `.tersely/audit/` contains the records of the run, and git ignores it.

## `tersely-find-rationale`

Ask the agent to resolve the lines that `tersely-audit` left.
It searches the code, the tests, the history and the source of other tools for each reason.
It proposes a comment only for a reason that it verified, and it asks you for the others.

## `tersely-doc-review`

Let the agent run this skill right before a commit that changes Markdown.
It changes the form of the text, and it leaves the content, the order and the structure to you.
If you agree, an agent first compares each claim with the code, and you decide each fix.

The skill changes a table only after you approve.

## `tersely-doc-audit`

Ask the agent to polish documents that exist.
The skill works as `tersely-doc-review` does, with the limits of `tersely-audit`.
