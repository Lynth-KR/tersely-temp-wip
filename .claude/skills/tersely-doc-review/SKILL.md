---
name: "tersely-doc-review"
description: "Use this skill right before each commit that adds or edits Markdown documents, also a small one. Rewriter subagents polish the prose of the change by the rules in separate git worktrees, and keep each claim and the structure. You judge each hunk of their diffs, and then `tersely check` reports no error. To polish existing documents without a commit, use the tersely-doc-audit skill. For the comments of code, use tersely-review."
---

# tersely-doc-review: polish the Markdown of a change before its commit

Load this skill right before each commit that adds or edits Markdown documents.
If a document changes after the review, review the changed parts again before the commit.
The pre-commit hook of Tersely blocks a commit with an error.
It cannot tell whether a rewrite keeps the meaning, or whether a claim still holds for the code.
This review polishes the form, keeps the content of the author, and then brings the errors to zero.
If the commit also changes the comments of code, use the `tersely-review` skill for them.

Tersely holds Markdown documents to these principles.
The rules, the checks and the steps below serve them.

1. The author decides what a document says, because the author wrote it for a purpose that a polish does not know.
   A polish changes the form, and it leaves the content, the scope and the order of the sections and blocks to the author.
   A gap, a poor order or a claim that the code contradicts goes to the user, and no agent fills or moves it alone.
2. Each sentence makes a claim, so it is a full sentence with a verb.
   A phrase or a label makes no claim, and a stop after a phrase does not make a sentence.
   A heading names a section, and a cell of a table holds data, so they can be phrases.
3. The text reads in one way, because a reader who must guess a condition or a strength can misuse what the document describes.
   A rewrite replaces each word, modal or hedge that allows two readings, and a claim states its condition.
   A guess never becomes a fact to clear a modal or a hedge.
4. One form holds in every document, because a text that a layout hides escapes each rule and each review.
   Code goes in a fence or in backticks.
   A directive states why its text must stay outside a rule, and it never hides an error that a rewrite can fix.
5. A rewrite keeps each claim and invents none, because a reader takes each sentence of a document as a fact.
   It uses no more words than its claims need.
   It keeps the structure of the document: its blocks, its code, the targets of its links, its HTML and its hard line breaks.
   It adds structure only in two ways.
   It puts backticks around a name of code, a command, a path or a flag, and it adds a directive for a wrong finding.
   The truth outranks the form: no agent invents a fact or drops a claim to satisfy a rule.
   If a rule asks for a guess or for the loss of a claim, the agent leaves the text.
   A judge or the user decides.
6. A passing check proves only the form that the linter reads, because the linter cannot judge truth or meaning.
   A judge reads the final text of the whole scope, and not only the diff.
   It approves only a text that holds to each principle, also where the change left an old fault in place.
7. The user answers for the documents.
   A new fact comes from the user, or in a review from the change that the commit holds.
   The fix of each claim that the code contradicts comes from the user.

## 1. Set the scope

The change is each edit since `HEAD`, staged or not.
Run `git status --porcelain --untracked-files=all` at the root of the repository.
If the index has an unmerged path, ask the user to resolve it before the review.
A staged change next to an unstaged edit or an untracked file means that the user staged only a part of the edits.
A new file counts only if this review reads its kind of file.
Then ask the user to stage the rest, or to stash it with `git stash push --keep-index --include-untracked`, before the next step.
The steps below stage each file of the scope whole, so they can stage an edit that the user kept out of the commit.
The scope holds each block of Markdown that the change adds or edits.
A block is a paragraph, an item of a list, a heading, a quote or a table.
A new document is in the scope whole.
If the request sets the scope, or if the scope is unclear, agree on it with the user.
If the scope is clear, set it alone.
Do not edit a block outside the scope.
The comments of code are no part of the scope, because the `tersely-review` skill reviews them.
If the scope has no Markdown block to review, report that and end.

## 2. Load the rules

   The instruction files of the project, such as `AGENTS.md` and `CLAUDE.md`, name its rule documents: each document that they import with `@` or link to.
   Use each rule document that sets rules for comments or for prose, and each section that it points to.
   Read a rule document only if its text is not in your context.
   A platform can load an imported document when the session starts, and a summary of the session can drop a document that you read.
   Do not search for rule documents by file name.
   If no instruction file points to such a document, use the defaults of Tersely, and say so in the report.
   The project's rules take precedence over the defaults.
   The defaults hold for each point that the project's rules do not cover.
   Find the command that runs Tersely in this project: `tersely` on the PATH, or the command of the project's hook or CI, such as `uvx tersely@0.0.5`.
   Below, `tersely check` means that command, and each editor gets it in its prompt.
   Of these documents, use the rules for prose and for Markdown, and not the rules only for comments.

Run each check that you read with `--format grouped`.
It names each file once.
A message that a file repeats goes once to a note at the end of that file, such as `[1]`.
If the check command does not know the format, use the default format.
Copy errors into a prompt in the default format, because each of its lines holds its whole message.

## 3. Choose the agents

At the first run of this skill in a session, ask the user which model and which effort each kind of agent uses.
Ask before the first agent starts.
Name each kind and its job, and recommend a model for each.
Use the answer for each later run in the session.
Do not choose a model yourself or save the answer as a preference.
If a report asks for the models of a run, record the models that the agents used.
This skill has two kinds of agent:

- `doc-checker` checks the claims of the scope against the code.
  It reads the code of each claim, so it costs more than the rewrite.
  Ask the user whether it runs, and recommend Sonnet 5.5 at medium effort for it.
- `doc-rewriter` rewrites the prose by the rules.
  Recommend Haiku 5.5 at low effort for it.

Use the answer about `doc-checker` for each later run in the session, as the answer about the models.

Find the runtime of the session before you start an agent.
The session runs in Orca if it has the environment variable `ORCA_CLI_COMMAND` or `ORCA_TERMINAL_HANDLE`.
Otherwise it runs in Claude Code alone.

In Orca, follow the `orchestration` skill of Orca, and start each agent as a worker:

- Pass `--agent`, `--model` and `--effort` for the kind of the agent.
- Begin the spec with `Read .claude/agents/<agent>.md and follow it.`, and then give the prompt.
- A worker sends its report with `worker_done`.

In Claude Code alone, start each agent as a subagent:

- Start a subagent of the type `<agent>`, or `tersely:<agent>` if you installed Tersely as a plugin.
  Pass the model and the effort for the kind of the agent.
- Start the agents that can go at the same time in one message.
  Run them in the foreground (`run_in_background: false`), because the next step reads their work.
- If the type is not available, start a general-purpose subagent with the same model and effort.
  Begin its prompt with `Read .claude/agents/<agent>.md and follow it.`.
  Claude Code reads a new or edited agent file in the running session, but not in a folder that `--add-dir` added.

## 4. Check the claims and fix the layout

If the user chose a `doc-checker`, start one for the scope, with this prompt:

```
You are the checker of the claims of one part. Follow the instructions of your agent file.

Lines to read:
<for each file: the path, lines <first>-<last>>
```

It changes nothing, so it needs no worktree.
For each claim that it reports, read the code that it names, and keep only the reports that the code confirms.
For a missing name, run the same searches with the same paths, and check that they cover each place where the project defines its names.
An agent that only reports can invent a problem.
Ask the user how to fix each claim that you confirm, because the content belongs to the author.
The wrong side can be the code.
Write the fix that the user gives.

Then run `tersely check --fix` on the Markdown files of the scope.
Read the diff of the fixes, and undo each fix outside the scope and each fix that changes the meaning.

## 5. Make a worktree for each part

Find the blocks of the scope at their current lines, because the fixes of step 4 can move them.
Split the scope into parts of at most 100 lines of prose.
Split between blocks, never inside a list, a table, a quote or a fence.
A longer block that you cannot split takes a part of its own.
Each agent that edits works in a worktree of its own, so the parts of one file can go at the same time.

Stage the files of the scope with `git add <file>...`, and take a snapshot of the index as the base:

```sh
base=$(git stash create)
```

`git stash create` writes the snapshot as a commit, and it changes neither the index nor the files.
If it prints nothing, the index holds no change, so use `HEAD` as the base.

- In Claude Code alone, make each worktree with `git worktree add --detach <folder outside the repository>/<part> "$base"`.
- In Orca, `worker-start` makes the worktree of each worker.
  Pass `--worktree new-child --base-branch "$base"`, and take the path of the worktree from the receipt.

## 6. Send a rewriter to each worktree

Run `tersely check --min-severity suggestion` on the Markdown files of the scope in the default format.
Give each part the errors in its lines.
For each file, use the terms of its effective configuration, or "none".
If the terms differ between files of a part, give its rewriter the terms by file.

Start the prompt of each rewriter with this template, and complete each field.
Give the rewriter nothing beyond the template, such as what a change does or why a sentence is there.
The rewriter reads the document as the next reader does, with the text and nothing else.

```
You are the rewriter of the documents of one part. Follow the instructions of your agent file.

Worktree: <the path of the worktree>
Lines to read:
<for each file: the path in the worktree, lines <first>-<last>>
Rules:
<the path of each rule document, or "tersely defaults">
Check command:
<the command that runs Tersely in this project>
Terms:
<the list of terms, or "none">
Errors:
<each error of the part, as the check command printed it>
```

In a second round, the errors are those of the check after the undo, and the rejections come at the end:

```
Rejections:
<for each rejected hunk: file:line, the rejected new text, and the reason>
<for each sentence that no hunk changed and that still breaks a rule: file:line, its text, and the reason>
```

Start one `doc-rewriter` agent for each part, with the prompt of the template.

## 7. Judge each hunk

A rewriter replies only that it finished, and it gives no reasons.
Judge each change from its old text and its new text alone, because a reason from the author of a change argues for the change.

1. Run `tersely check --same-structure <worktree>`, and read each place that it reports.
   It names each line where a Markdown file of the worktree differs from its base in more than prose.
   A change of the structure can be only one of these two:
   - Backticks around a name of code, a command, a path or a flag that the old text holds as plain text
   - A new `ignore` directive after the text of a line, for a wrong finding, with its rule and its reason

   Reject each hunk with another change of the structure, also if the hunk holds one of the two.
   Reject each hunk that changes a line outside the lines of the part too.
   If a hunk adds a directive or changes a line that a directive covers before or after the hunk, run `tersely check --ignore-directives --min-severity suggestion <file>` in the worktree.
   Add `--suppressions-location <a path that does not exist>`, so the suppressions file hides nothing either.
   Each finding of a rule of the directive on a line that the directive covers is a finding that it hides.
   Reject the hunk unless each of them is wrong, also one that the old text hid.
2. Read the diff of the worktree with `git -C <worktree> diff --word-diff`.
3. If a hunk changes the text of a heading, search the repository for links to its anchor, such as `#the-old-heading`.
   Reject the hunk if such a link exists.
   Check whether the edit changes the anchor of another heading.
   Reject the hunk if a link points to such an anchor.
   Keep the error of such a heading for the question to the user, as the defaults below say.
4. Approve a hunk only if each of these holds:
   - Each claim of the old text stays in the new text, and the new text adds no claim.
   - The new text keeps the meaning of the old text, as the checklist below says.
   - Each sentence of the new text has the form of the rules, or of the defaults below where the rules say nothing.
     A stop after a phrase does not make a sentence.
   - The new text reads in one way, and no sentence of it contradicts another.
   - The new text adds no name that the list of terms replaces, unless the name means another thing there.
   - The new text holds to each principle above, also where this list names no way to break it.
     A passing check is no reason to approve.
5. Write a verdict for each hunk: `file:line approve`, or `file:line reject: <reason>`.
   These verdicts are the record of the review, so do not skip one.
6. Undo each rejected hunk in the worktree.
   If an approved change remains, take it into your files with `git -C <worktree> diff --binary | git apply --3way`.
   If it reports a conflict, keep the approved text of each side, stage the file, and check it again.
   If the two cannot both stay, keep the text that you took first, and report the other.
7. If 10 or fewer hunks fail, or at most a tenth of the hunks, fix their text yourself, and stage the file.
   `git apply --3way` of the next part fails on a file whose text differs from the index.
   Otherwise, remove the worktree, stage the files again, and make a new worktree as above.
   Run `tersely check --min-severity suggestion` on the files of the part in the default format, because an undo can bring back an error.
   Find the lines of the part again, because the hunks of step 6 can move them.
   Send the errors in those lines and the rejections to a new rewriter there.
   A part gets one new rewriter at most, so it gets at most 2 rounds.
   After the second round, fix the text yourself and stage the file, or keep the old text.
8. Remove the worktree.
   In Claude Code alone, run `git worktree remove --force <worktree>`.
   In Orca, end the worker as the `orchestration` skill of Orca says.

## 8. Bring the errors to zero

The hook checks whole files, so check each Markdown file of the commit.

1. Run `tersely check --fix` on the Markdown files of the commit.
   Undo each fix outside the scope and each fix that changes the meaning.
2. Run `tersely check` on the Markdown files of the commit, and fix each error in the scope.
   A rewriter leaves an error that needs a fact that the document does not give, such as the reason of an expectation.
   Give the fact from the change that the commit holds, or ask the user.
   Ask the user about the error of a heading that a link points to, as the defaults below say.
   An error that the suppressions file records does not count.
3. If an error lies outside the scope, ask the user whether to widen the scope.
   The other choice is to record the old errors with `tersely check --suppress-all <file>...` on the Markdown files of the commit, after the fixes in the scope.
4. Run the checks of the project for its documents.
   Examples are a build of the site, a check of the links and a test of the examples.

A warning or a suggestion marks a candidate.
Change the text only if it breaks a rule.

## 9. Read the scope

Read each block of the scope in its final text, as its last reader.
Fix each sentence that breaks a principle, the rules or the defaults, and run the checks of step 8 again on its file.
After the last fix, run `tersely check` on the Markdown files of the commit, then stage the fixes of steps 8 and 9.

## 10. Report

In the reply before the commit, name these things:

- The rule documents that you used, or that you used the defaults
- Whether a `doc-checker` ran, and each claim that the code contradicts with the fix of the user
- The verdict of each hunk, with the reason of each rejection
- The output of the last run of `tersely check`

## The meaning checklist

A rewrite keeps the meaning of the old text.
Each of these things stays as it was:

- A condition, a purpose and a cause.
  "So that" states a purpose, and "so" states a result.
  The cause and the effect do not change places.
- A hypothesis.
  If a `would` states a hypothesis, state its condition with "If" or "Without" when the document gives it.
  Otherwise keep the `would` and the hypothesis as they are.
  A `would` of a past habit stays.
  A quotation stays word for word.
  In indirect speech, the `would` stays, and so does the speaker, if the text names one.
  Do not turn a hypothesis into a fact or into a possibility.
- The strength of each claim.
  A possibility stays a possibility, a requirement stays a requirement, and a fact stays a fact.
  A word of frequency or likelihood, such as `usually`, `rarely` or `probably`, stays.
  A `should` about what the reader or a caller does states a requirement or advice.
  A `should` about the state of a program or a system states an expectation.
  A `should` becomes `must` only if it states a requirement.
  If it states an expectation, such as `The build should take a minute`, state the reason or the condition that makes it true.
  If it states advice, state the fact behind the advice.
  Do not turn an expectation or advice into a bare fact or a requirement.
- Each word of quantity, such as "every", "each", "all" and "only", and each negation.
- The actor of each action.
  A new subject, such as the subject of a passive that becomes active, names the actor that the document gives.
  Check each new subject against that place in the document, and do not name an actor that the document does not give.
- The thing that each pronoun, possessive and `the` with a noun points to.
  `This`, `that`, `these`, `those` and `such` point to a thing too, when they stand before a noun or alone.
  A split, a new subject or a moved clause can point the word to another thing.
  You can write the name of the thing in place of the word, such as `the output of the build`.
  For example, after `The build writes a report to the cache.`, the sentence `Delete it to start again.` does not become `Delete the cache to start again.`, because `it` names the report.
- The relation between the parts of a sentence that you split.
  A connective, such as "because" or "so", keeps it.
  No piece of the old sentence stays behind as a fragment.
- The thing that a sentence points to in another part of the document, such as `the steps above` or `the next section`.
  A rewrite that moves or splits the sentence keeps it where that thing still lies above or next.

Two changes look like fixes but change the meaning:

- A relative clause, such as `where two columns share their type`, narrows a noun.
  It is not a condition, so it stays after its noun.
- A sentence that states one relation between several things states one fact.
  Do not split it.

## The form

The tersely defaults for documents:
- Full sentences, each with a verb and a stop at its end.
  A stop after a phrase does not make a sentence.
- A heading names a section, so it can be a phrase without a stop.
  A cell of a table can be a phrase too.
- Write a phrase as the full sentence that it means, and add no claim.
  For example, `Support for Windows and macOS.` under the heading of a tool becomes `The tool supports Windows and macOS.`.
- A list after a sentence that ends with a colon continues that sentence, so its items can be phrases without a stop.
  All items of one list end in the same way.
- An item that names a subject can hold a nested list with the full sentences about that subject.
- One fact per sentence, the condition before the statement, at most 25 words per sentence, and no two sentences on one line.
- Active voice where the document names the actor and the actor matters.
  A passive is correct if the document does not name the actor, or if the actor does not matter.
  It is correct too if the object matters more than the actor.
  Do not search the code for the actor, because a document that names what only the code shows ties itself to the code.
- Allowed modal verbs only (`can`, `will`, `must`).
- American spelling, no contractions, no semicolons, no em dashes, no idiomatic phrasal verbs.
  The check knows only a list of British spellings and phrasal verbs, so read for the others too.
- English in ASCII.
  Backticks can hold a character outside ASCII.
- A name of code, a command, a path and a flag go in backticks.
- Keep the code, the targets of links and images, the HTML, the front matter and the hard line breaks as they are.
  The text of a link is prose, so it can change, but its target stays.
- The text of a heading changes only to fix an error, because a link can point to its anchor.
  If a link points to its anchor, or to the anchor of another heading that the change moves, the heading stays as it is.
  Its error goes to the user, who decides whether to change the heading with each link to its anchor, or to keep the heading.
  The question names the links that a search of the repository finds.
  It also says that a search finds no link from outside the repository, such as one in a release note.
  A heading that the user keeps takes an `ignore` directive, whose reason says that the user keeps the heading for its links.
  Put that directive right after the last word of the heading, with no space before it.
  A space stays in the text of the heading, and a renderer can make the anchor from that text.
- In Markdown, put a new directive after the text of its line, as `ignore`.
  An example is `You should restart. <!-- tersely: ignore[Modals] the line quotes a style guide -->`.
  A directive on a line of its own splits a paragraph, a list or a quote.
  On a line that ends with a hard line break, put the directive before the two spaces or the backslash.
- A directive suppresses each finding of its rules on its line.
  So before you add one, fix each true finding of the rules that it names on that line.
  If a true finding of a rule stays there because its fix needs a fact, name no directive for that rule on that line.
  Then a wrong finding of that rule on that line stays too, until the fact comes.
- Join or break a line with a directive by hand only if each finding that the directive hides stays on its line.
  No other finding of its rules can come to that line either.
