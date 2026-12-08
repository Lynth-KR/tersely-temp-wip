---
name: "tersely-review"
description: "Use this skill right before each commit of a change, also a small one. Editor subagents edit the comments of the change in separate git worktrees: they delete what the code already says and keep the why. You judge each hunk of their diffs, and then `tersely check` reports no error. To review the comments of existing code without a commit, use the tersely-audit skill."
---

# tersely-review: review the comments of a change before its commit

Load this skill right before each commit, after the code passes its tests.
If the code changes after the review, review the changed parts again before the commit.
The pre-commit hook of Tersely blocks a commit with an error.
It cannot tell whether a comment is needed, true, or still means what it meant.
This review judges that first, and then it brings the errors to zero.

Tersely holds comments to these principles.
The rules, the checks and the steps below serve them.

1. A comment says what its reader cannot get from the code that the reader sees, because a redundant line goes stale and buries the warnings.
   The reader of an inline comment sees the code, and the caller who reads a doc comment sees only the name and the signature.
   So an inline comment holds a reason, a constraint, a warning, or an outside fact.
   A rejected alternative, a measurement or a failed attempt stays too, because it stops the next reader from the obvious way.
   If the decision is unclear, the comment stays, because a lost warning costs more than a redundant line.
2. Each sentence makes a claim that a reader can check against the code, so it is a full sentence with a verb.
   A phrase, a label or the cell of a table makes no claim, and a stop after a phrase does not make a sentence.
   A filler verb around a restatement of the code makes no claim either, so such a sentence is a candidate for a deletion.
3. The text reads in one way, because a reader who must guess a condition or a strength can break the code.
   A rewrite replaces each word, modal or hedge that allows two readings, and a claim states its condition.
   A guess never becomes a fact to clear a modal or a hedge.
4. One form holds in every comment, because a text that a layout hides escapes each rule and each review.
   Prose is full sentences or the items of a list, never aligned columns.
   Code goes in a fence or after a prompt.
   A directive states why its text must stay outside a rule, and it never hides an error that a rewrite can fix.
5. A rewrite keeps each claim and invents none, because a reader takes each comment as a fact about the code.
   It uses no more words than its claims need.
   The truth outranks the form: no agent invents a fact or drops a claim to satisfy a rule.
   If a rule asks for a guess or for the loss of a claim, the agent leaves the text.
   A judge or the user decides.
6. A passing check proves only the form that the linter reads, because the linter cannot judge need, truth or meaning.
   A judge reads the final text of the whole scope, and not only the diff.
   It approves only a text that holds to each principle, also where the change left an old fault in place.
7. The user answers for the comments.
   A new fact that the code does not show comes from the user.
   In an audit, each deletion and each contradiction goes to the user too.
   The line `THE IMPLEMENTATION BELOW IS NON-OBVIOUS AND NEEDS A COMMENT EXPLAINING THE RATIONALE.` marks code whose reason no comment gives yet.
   No agent changes its words.
   An agent deletes it only when it writes the reason that the user gave in its place, or when the user tells it to.
   A line break between its words is no change, so it can wrap to fit the length of a line.

## 1. Set the scope

The change is each edit since `HEAD`, staged or not.
Run `git status --porcelain --untracked-files=all` at the root of the repository.
If the index has an unmerged path, ask the user to resolve it before the review.
A staged change next to an unstaged edit or an untracked file means that the user staged only a part of the edits.
A new file counts only if this review reads its kind of file.
Then ask the user to stage the rest, or to stash it with `git stash push --keep-index --include-untracked`, before the next step.
The steps below stage each file of the scope whole, so they can stage an edit that the user kept out of the commit.
The scope holds each comment, doc comment and docstring that the change adds or edits.
It also holds each existing comment over code that the change edits, and the header comment of each changed file.
If the request sets the scope, or if the scope is unclear, agree on it with the user.
If the scope is clear, set it alone.
Do not edit a comment outside the scope.
If the scope has no comment to review, report that and end.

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

Run each check that you read with `--format grouped`.
It names each file once.
A message that a file repeats goes once to a note at the end of that file, such as `[1]`.
If the check command does not know the format, use the default format.
Copy errors into a prompt in the default format, because each of its lines holds its whole message.

## 3. Check what the comments claim

You know what the change of the code does, and an editor does not.
Read each comment of the scope, and fix each claim that the code does not make true.

Then run `tersely check --fix` on the files of the scope.
Read the diff of the fixes, and undo each fix outside the scope and each fix that changes the meaning.

## 4. Make a worktree for each part

Split the scope into parts of at most 100 lines of comments.
Do not split one comment block, such as a doc comment or a docstring, between two parts.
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

## 5. Send an editor to each worktree

Start the prompt of each editor with this template, and complete each field.
Give the editor nothing beyond the template, such as what a change does or why a comment is there.
The editor reads the comments as the next reader does, with the code and nothing else.

```
You are the editor of the comments of one region. Follow the instructions of your agent file.

Worktree: <the path of the worktree>
Lines to read:
<for each file: the path in the worktree, lines <first>-<last>>
Rules:
<the path of each rule document, or "tersely defaults">
Check command:
<the command that runs Tersely in this project>
```

In a second round, add the rejections at the end:

```
Rejections:
<for each rejected hunk: file:line, the rejected new text, and the reason>
```

Start one `comment-editor` agent for each part, with the prompt of the template.

At the first run of this skill in a session, ask the user which model and which effort each kind of agent uses.
Ask before the first agent starts.
Name each kind and its job, and recommend a model for each.
Use the answer for each later run in the session.
Do not choose a model yourself or save the answer as a preference.
If a report asks for the models of a run, record the models that the agents used.
This skill has one kind of agent, `comment-editor`, which edits comments by the rules.
Recommend Haiku 5.5 at low effort for it.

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

## 6. Judge each hunk

An editor replies only that it finished, and it gives no reasons.
Judge each change from its old text and its new text alone, because a reason from the author of a change argues for the change.

1. Run `tersely check --comments-only <worktree>`, and reject each hunk that changes code.
   It names each line where the worktree differs from its base in more than comments.
   Reject each hunk that changes a line outside the part too.
2. Read the diff of the worktree with `git -C <worktree> diff --word-diff`.
3. Approve a hunk only if each of these holds:
   - The deleted text says only what the code does or how, or a history that does not explain why the code is as it is.
   - The new text keeps the meaning of the old text, as the checklist below says.
   - Each sentence of the new text has the form of the rules, or of the defaults below where the rules say nothing.
     A stop after a phrase does not make a sentence.
   - The new text reads in one way, and no sentence of it contradicts another.
   - The new text puts no prose in aligned columns, such as a table.
     A directive that keeps a table gives why the text must be a table, and the table holds data, not prose.
   - Each claim of the new text is true for the code.
   - After a deletion, no remaining sentence of the comment block breaks, as the item "After each deletion" in "Which comments stay" below says.
     Compare the whole old block with the whole new block in the worktree, also the lines that the hunk does not show.
   - The new text holds to each principle above, also where this list names no way to break it.
     A passing check is no reason to approve.
4. Write a verdict for each hunk: `file:line approve`, or `file:line reject: <reason>`.
   These verdicts are the record of the review, so do not skip one.
5. Undo each rejected hunk in the worktree.
   Then read again each block that an undone hunk touched, because the undone hunk can have held the repair of a deletion.
   If a deletion in that block now breaks a remaining sentence, undo it and each change that the editor made for it.
   Change the verdict of each undone hunk to a rejection.
   Repeat until each block holds.
   If an approved change remains, take it into your files with `git -C <worktree> diff --binary | git apply --3way`.
   If it reports a conflict, keep the approved text of each side, stage the file, and check it again.
   If the two cannot both stay, keep the text that you took first, and report the other.
6. If 10 or fewer hunks fail, or at most a tenth of the hunks, fix their comments yourself, and stage the file.
   `git apply --3way` of the next part fails on a file whose text differs from the index.
   Otherwise, remove the worktree, stage the files again, make a new worktree as above, and send the rejections to a new editor there.
   A part gets at most 2 rounds of rejections.
   After the second round, fix the comment yourself and stage the file, or keep the old text.
7. Remove the worktree.
   In Claude Code alone, run `git worktree remove --force <worktree>`.
   In Orca, end the worker as the `orchestration` skill of Orca says.

If a deleted text holds a reason that the project must keep, put it in the commit message.

## 7. Bring the errors to zero

The hook checks whole files, so check each file of the commit.

1. Run `tersely check --fix` on the files of the commit.
   Undo each fix outside the scope and each fix that changes the meaning.
2. Run `tersely check` on the files of the commit, and fix each error in the scope.
   An editor leaves an error that needs a fact that its code does not show, such as the reason of an expectation.
   An error that the suppressions file records does not count.
3. If an error lies outside the scope, ask the user whether to widen the scope.
   The other choice is to record the old errors with `tersely check --suppress-all <file>...` on the files of the commit, after the fixes in the scope.
4. If an approved change can affect behavior or tests, such as the example in a doc comment, run the tests again.

A warning or a suggestion marks a candidate.
Change the comment only if it breaks a rule.
After the last fix, run `tersely check` on the files of the commit, then stage the fixes of this step.

## 8. Report

In the reply before the commit, name these things:

- The rule documents that you used, or that you used the defaults
- The verdict of each hunk, with the reason of each rejection
- The output of the last run of `tersely check`
- What went into the commit message

## Which comments stay

In an inline comment, delete each sentence that says what the code does or how it does it, and keep the why.
The why is what the code cannot say: a reason, a constraint, a warning, or an outside fact.

- A sentence that reads as how can hold a why.
  Take the why out of such a sentence, and write it again.
- A cost, such as a complexity, a count of allocations or a size in bytes, is a why if it explains a choice.
  For example, `Each term costs a few comparisons.` explains why a short sum merges in place.
  Keep its unit and its scope.
- Delete a history of the code, unless it explains why the code is as it is.
  The history can be of the change that you commit now, such as `// Now uses a map.`.
  It can also be of earlier versions, such as `// This was a list before 0.3.`.
  However, keep a rejected alternative and its reason, the measurement behind a choice, and an attempt that failed.
  They stop the next reader from a return to the obvious way.
  A measurement keeps its conditions or its source.
- The reader of a doc comment is a caller who does not read the code, so what the item does is its content.
  A doc comment first says what its item is or what it does.
  Delete a doc comment whose item says enough with its name and its signature.
- A test whose name says which case it checks needs no doc comment.
  Otherwise, its doc comment says only what the name cannot say, such as why the test takes its input.
- Read a phrase, such as `A small instance for testing.`, as the full sentence that it means.
  If that sentence says only what the code says, such as the name or the type of its item, delete the phrase.
  Otherwise keep it for its claim.
  A heading of Markdown and a cell of a table are no such phrases, so this rule does not apply to them.
- A file header comment stays only for the usage of a script, the source of ported code, or a caution for the file.
- After each deletion, read the comment block that remains from its first line, as a reader who never saw the deleted text.
  If the first sentence goes, the next sentence becomes the first one, and no sentence before it introduces its subject.
  A remaining sentence breaks if one of these holds:
  - A word takes its meaning from other text, and the reader cannot find that subject, set, contrast or step without doubt.
    The word also breaks if it now points to another subject than before.
    For example, the deletion of the middle sentence of `The backup cache is small. The primary cache holds live entries. It is capped.` moves the cap to the backup cache.
    The reader looks in the remaining block and in the code that the block describes.
    For a doc comment, that code is the name and the signature of its item.
    For an inline comment, it is the code that the comment describes.
    Such words are pronouns (`it`, `they`), possessives (`its`, `their`) and `the` with a noun (`the rows`, `the other end`).
    `This`, `that`, `these`, `those` and `such` are such words when they stand before a noun or alone.
    `Then`, `so`, `otherwise`, `instead`, `also`, `too`, `above` and `below` are such words only when their condition, reason or counterpart is outside their own sentence.
  - The sentence is false without the deleted text.
  - The sentence was the reason or the premise of the deleted text, and the reader no longer finds what it is the reason for.
    For example, the deletion of `The flag changes only after the transfer.` from `The flag changes only after the transfer. The writes route by the flag.` leaves a reason without its conclusion.
  - The sentence now describes other code, such as the declaration below instead of the code that the deleted text named.
  A deletion goes only if each remaining sentence holds after it, with the changes that the instructions above allow you.
  Otherwise, the deleted text stays.
- If the decision is unclear, keep the comment, because a deleted warning costs more than a redundant line.

| Old text | New text |
|---|---|
| `// Loop over the rows and add up the widths.` | (deleted) |
| `// The rows of the table.` before `std::vector<Row> rows;` | (deleted) |
| `// Copy the buffer before the call, because the callback can free it.` | `// The callback can free the buffer.` |
| `// Retry up to 3 times. The server drops the first request after a restart.` | `// The server drops the first request after a restart.` |
| `// The server closes an idle connection after 30 s.` | (stays) |
| `// Ends that are not integers.` `// The functions that take such ends match exactly.` | (does not go as it is, because `such ends` points to the first sentence) |

## The meaning checklist

A rewrite keeps the meaning of the old text.
Each of these things stays as it was:

- A condition, a purpose and a cause.
  "So that" states a purpose, and "so" states a result.
  The cause and the effect do not change places.
- A hypothesis.
  If a `would` states a hypothesis, state its condition with "If" or "Without" when the text or the code gives it.
  Otherwise keep the `would` and the hypothesis as they are.
  A `would` of a past habit stays.
  A quotation stays word for word.
  In indirect speech, the `would` stays, and so does the speaker, if the text names one.
  Do not turn a hypothesis into a fact or into a possibility.
- The strength of each claim.
  A possibility stays a possibility, a requirement stays a requirement, and a fact stays a fact.
  A word of frequency or likelihood, such as `usually`, `rarely` or `probably`, stays.
  A `should` about what a person or a caller does states a requirement or advice.
  A `should` about the state of the program states an expectation.
  A `should` becomes `must` only if it states a requirement.
  If it states an expectation, such as `This should never happen`, state the reason or the condition that makes it true.
  If it states advice, state the fact behind the advice.
  Do not turn an expectation or advice into a bare fact or a requirement.
- Each word of quantity, such as "every", "each", "all" and "only", and each negation.
- The actor of each action.
  A new subject, such as the subject of a passive that becomes active, names the actor that the old text or the code gives.
  Check each new subject against that place, and do not name an actor that neither gives.
- The thing that each pronoun, possessive and `the` with a noun points to.
  `This`, `that`, `these`, `those` and `such` point to a thing too, when they stand before a noun or alone.
  A split, a new subject or a moved clause can point the word to another thing.
  You can write the name of the thing in place of the word, such as `the result of insertAll`.
  For example, after `insertAll stops at the first key that repeats.`, the sentence `Its result is ignored here.` does not become `This constructor ignores its result.`, because `its` can name the constructor.
- The relation between the parts of a sentence that you split.
  A connective, such as "because" or "so", keeps it.
  No piece of the old sentence stays behind as a fragment.

Two changes look like fixes but change the meaning:

- A relative clause, such as `where two columns share their type`, narrows a noun.
  It is not a condition, so it stays after its noun.
- A sentence that states one relation between several things states one fact.
  Do not split it.

## The form

The tersely defaults:
- Full sentences, each with a verb and a stop at its end, also after a colon and at the end of a line of code.
  A stop after a phrase does not make a sentence.
- The summary of a declaration, the first sentence of a doc comment and a file header are full sentences too.
  Only the summary of a function can omit its subject and start with its verb, such as `Returns the row of the key.`.
  The text of a tag, such as the description of a parameter, can be a noun phrase.
- A heading of Markdown names a section, so it can be a phrase without a stop, also inside a doc comment.
  An example is `# Examples` in a doc comment of Rust.
  A cell of a table can be a phrase too.
- Write a phrase as the full sentence that it means, and add no claim.
  For example, `// A small instance for testing.` becomes `// The tests use this small instance.`.
- A list after a sentence that ends with a colon continues that sentence, so its items can be phrases without a stop.
  All items of one list end in the same way.
- A list ends at a blank comment line, and without one the next line continues the last item.
- Never put prose in aligned columns, such as a table of names and their reasons, or in an indented list.
  `Aligned` reports such text, because no other rule reads it.
  Write a list without an indent instead.
  An item can name its subject, and a nested list below it holds the full sentences about that subject.
  For example:

  ```
  # These checks are off everywhere:
  # - `modernize-use-trailing-return-type`
  #   - It is only for style.
  #   - The code convention is Google style.
  ```

  Put code in a fence of three backticks, or after a `$ ` prompt for a command, because an indent marks no code.
  In a doc comment, its doc tool decides what is code, such as a block after `::` in a Python docstring.
  Keep a table only if its rows and columns are data, such as the output of a program, and not prose.
  Put it between `tersely: off[Aligned] <why the text must be a table>` and `tersely: on`.
- One fact per sentence, condition before statement, at most 25 words per sentence, and no two sentences on one line.
- An exception of another linter, such as `// NOLINTNEXTLINE(check)`, takes its reason from its own line or from a comment right above it.
  That comment is a plain comment on a line of its own, and not a doc comment or another directive.
  If the line of the exception is too long, move its reason to such a comment.
  The reason of a `tersely:` directive stays on the line of the directive.
- Active voice where the old text or the code names the actor and the actor matters.
  If neither names the actor, if the actor does not matter, or if the object matters more than the actor, a passive is correct.
- Allowed modal verbs only (`can`, `will`, `must`).
- American spelling, no contractions, no semicolons, no em dashes, no idiomatic phrasal verbs.
- English in ASCII.
  Backticks can hold a character outside ASCII.
- A name of code goes in backticks.
