---
name: "tersely-review"
description: "Use this skill right before each commit of a change, also a small one. Editor subagents edit the comments of the change in separate git worktrees: they delete what the code already says, retain the why, and report changed code whose reason no comment states. You judge each hunk and each rationale report, and then `tersely check` reports no error. To review the comments of existing code without a commit, use the tersely-audit skill."
---

# tersely-review: review the comments of a change before its commit

Load this skill right before each commit, after the code passes its tests.
If the code changes after the review, review the changed parts again before the commit.
If the project installs the pre-commit hook of Tersely, that hook blocks a commit with an error.
It cannot determine whether a comment is needed, true, or still means what it meant.
This review judges that first, and then it reduces the errors to zero.
If the commit also changes Markdown documents, use the `tersely-doc-review` skill for them.

Tersely requires comments to follow these principles.
The rules, the checks and the steps below serve them.

1. A comment says what its reader cannot learn from the code that the reader sees, because a redundant line becomes outdated and obscures the warnings.
   The reader of an inline comment sees the code, and the caller who reads a doc comment sees only the name and the signature.
   So an inline comment contains a reason, a constraint, a warning, or an outside fact.
   A rejected alternative, a measurement or a failed attempt stays too, because it prevents the next reader from repeating the obvious approach.
   If the decision is unclear, the comment stays, because a lost warning costs more than a redundant line.
2. Each sentence makes a claim that a reader can check against the code, so it is a full sentence with a verb.
   A phrase, a label or the cell of a table makes no claim, and a stop after a phrase does not make a sentence.
   A filler verb around a restatement of the code makes no claim either, so such a sentence is a candidate for a deletion.
3. The text allows only one reading, because a reader who must guess a condition or a strength can break the code.
   A rewrite replaces each word, modal or hedge that allows two readings, and a claim states its condition.
   A rewrite never presents a guess as a fact to remove a modal or a hedge.
4. Every comment uses one form, because no rule and no review reads a text that a layout hides.
   Prose is full sentences or the items of a list, never aligned columns.
   Code goes in a fence or after a prompt.
   A directive states why its text must stay outside a rule, and it never hides an error that a rewrite can fix.
5. A rewrite retains each claim and invents none, because a reader treats each comment as a fact about the code.
   It uses no more words than its claims need.
   The truth outranks the form: no agent invents a fact or drops a claim to satisfy a rule.
   If a rule asks for a guess or for the loss of a claim, the agent leaves the text.
   A judge or the user decides.
6. A passing check proves only the form that the linter reads, because the linter cannot judge need, truth or meaning.
   A judge reads the final text of the whole scope, and not only the diff.
   It approves only a text that follows each principle, also where the change left an old fault in place.
7. The user is accountable for the comments.
   A new fact that the code does not show comes from the user.
   In an audit, each deletion and each contradiction is reported to the user too.
   The line `THE IMPLEMENTATION BELOW IS NON-OBVIOUS AND NEEDS A COMMENT EXPLAINING THE RATIONALE.` marks code whose reason no comment states yet.
   No agent changes its words.
   An agent deletes it only when it writes the reason that the user provided in its place, or when the user tells it to.
   A line break between its words is not a change, so the line can wrap to fit the length of a line.

## 1. Set the scope

The change is each edit since `HEAD`, staged or not.
Run `git status --porcelain --untracked-files=all` at the root of the repository.
If the index has an unmerged path, ask the user to resolve it before the review.
In the two conditions below, do not count a file that an earlier `tersely-doc-review` run staged for this commit.
If the repository has both staged edits and unstaged or untracked code files, the user staged only part of the edits.
Then ask the user to stage the rest (preferred) or stash it with `git stash push --keep-index --include-untracked` before the next step.
The steps below stage each file of the scope whole, so they can stage an edit that the user excluded from the commit.
If untracked code files exist and the index has no staged changes, list them and ask the user whether the commit includes them.
Here, code files are files of code that Tersely reads, not Markdown.
The scope contains each comment, doc comment and docstring in code files that the change adds or edits.
It also contains each existing comment over code that the change edits, and the header comment of each changed file.
Record the line ranges of added or edited code in each changed code file too, so the editor can inspect them for missing rationale comments.
If the request sets the scope, or if the scope is unclear, agree on it with the user.
If the scope is clear, set it alone.
Do not edit a comment outside the scope.
If the scope has neither a comment to review nor added or edited code to inspect, report that and end.

## 2. Load the rules and choose the agents

The instruction files of the project, such as `AGENTS.md` and `CLAUDE.md`, name its rule documents: each document that they import with `@` or link to.
Use each rule document that sets rules for comments or for prose, and each section that it links to.
Read a rule document only if its text is not in your context.
A platform can load an imported document when the session starts, and a summary of the session can drop a document that you read.
Do not search for rule documents by file name.
If no instruction file points to such a document, use the defaults of Tersely, and say so in the report.
The project's rules take precedence over the defaults.
The defaults apply to each point that the project's rules do not cover.
Find the command that runs `tersely check` in this project.
Use `tersely check` when `tersely` is on the PATH, or the command of the project's hook or CI, such as `uvx tersely@0.0.5 check`.
When the command uses a local binary path instead of the PATH, write its absolute path so it works from any worktree.
Below, `tersely check` means that command.
Each editor receives that command with `--suppressions-location <a path that does not exist>` in its prompt.

Check the project configuration for enabled documentation lints, such as `missing_docs` in Rust, `exported` of revive, or docstring rules of ruff or eslint.
Find the format check and lint checks of the project in its CI or hooks, such as `cargo fmt --check`, `ruff format --diff`, or `clang-format --dry-run`.
Run them once on the current files before step 3 and record their output so step 7 can distinguish new failures from pre-existing ones.
For each file in the scope, read the `terms` of its effective configuration, or "none".
If the terms differ between files of a part, provide them by file in the editor prompt.

Run each check that you read with `--format grouped`.
That format prints the path of each file once.
A message that repeats within one file appears once, as a note at the end of that file, such as `[1]`.
If the check command does not know the format, use the default format.

At the first run of this skill in a session, ask the user which model and which effort each kind of agent uses.
Ask before the first agent starts.
Name each kind and its job, and recommend a model for each, unless this skill says to recommend none.
In Antigravity alone, list the models that `invoke_subagent` accepts in this session, including concrete model and effort options.
A model of another company, such as Claude or GPT, is a choice only in Orca.
Use the answer for each later run in the session.
Do not choose a model yourself or save the answer as a preference.
If a report asks for the models of a run, record the models that the agents used.
This skill has one kind of agent, `comment-editor`.
It deletes redundant comments, rewrites the rest by the rules, and reports changed code whose reason no comment states.
In Orca, recommend no model, because no measurement favors one.
In Antigravity alone, present the model and effort options from `invoke_subagent`, and recommend none.

Find the runtime of the session before you start an agent.
The session runs in Orca if it has the environment variable `ORCA_CLI_COMMAND` or `ORCA_TERMINAL_HANDLE`.
Otherwise it runs in Antigravity alone.

In Orca, follow the `orchestration` skill of Orca, and start each agent as a worker:

- Below, `<orca>` is the Orca CLI executable that the `orchestration` skill of Orca resolves.
- Pass `--agent` with the Orca agent id that runs the chosen model (such as `claude`), and pass `--effort` only with `--model`.
- Begin the spec with `Read .agents/agents/<agent>.md and follow it.`, and then include the prompt.
- A worker sends its report with `worker_done`.
  When an agent file asks to report only `DONE`, the body of `worker_done` is `DONE`.

In Antigravity alone, start each agent as a subagent with `invoke_subagent`:

- Pass `TypeName: "self"`, `Workspace: "inherit"`, a distinct `Role`, and the `Model` that the user chose (or `"inherit"` when the agent uses your own model).
- Begin `Prompt` with `Read .agents/agents/<agent>.md and follow it.`, and then give the prompt.
- Start independent agents in parallel in one turn, then end your turn without polling and wait for their completion messages.

## 3. Check what the comments claim

You know what the change of the code does, and an editor does not.
Read each comment of the scope, and fix each claim that the code does not make true.

Then run `tersely check --fix` on the code files of the scope.
Read the diff of the fixes, and undo each fix outside the scope.

## 4. Make a worktree for each part

Split the scope into parts of at most 100 lines of comments.
Do not split one comment block, such as a doc comment or a docstring, between two parts.
Record the exact line ranges of comments in the scope and of added or edited code for each file in each part.
Include changed code files with no comments in scope in a part too, with `Comment lines to edit: none`.
Run `tersely check --min-severity suggestion --suppressions-location <a path that does not exist>` on the scope's code files before starting editors.
Step 6 compares each worktree against that output to detect new errors.
Each agent that edits works in a worktree of its own, so agents can edit the parts of one file in parallel.

Stage the files of the scope with `git add <file>...`, and create a snapshot of the tracked working tree as the base:

```sh
base=$(git stash create)
```

`git stash create` writes that snapshot as a commit, and it changes neither the index nor the files.
If it prints nothing, neither the index nor the tracked files differ from `HEAD`, so use `HEAD` as the base.

- Outside Orca, create each worktree with `git worktree add --detach <folder outside the repository>/<part> "$base"`.
- In Orca, `worker-start` creates the worktree of each worker.
  Pass `--worktree new-child --base-branch "$base" --setup skip`.
  In the worker's prompt, write `Worktree: the folder where you start` and list each file path relative to the repository root.
  Read the created worktree path from the receipt, and read its branch name with `git -C <worktree> branch --show-current` before removing it.

## 5. Send an editor to each worktree

Start the prompt of each editor with this template, and complete each field.
Give the editor nothing beyond the template, such as what a change does or why a comment is there.
The editor reads the comments as the next reader does, with the code and nothing else.
In Orca, write `the folder where you start` as the worktree and use repository-relative file paths.

```
You are the editor of the comments of one part. Follow the instructions of your agent file.

Worktree: <the path of the worktree, or "the folder where you start" in Orca>
Comment lines to edit:
<for each file: the path in the worktree, and each line range of comments in the scope, or "none">
Changed code to inspect:
<for each file: the path in the worktree, and each line range of added or edited code, or "none">
Rules:
<the path of each rule document, or "tersely defaults">
Documentation lints:
<each enabled documentation lint of the project, or "none">
Terms:
<the list of terms from the effective configuration (by file if they differ), or "none">
Check command:
<the command that runs `tersely check` in this project, with the options that this skill names>
```

In a second round, set `Changed code to inspect` to `none`, because round 1 already inspected the code.
Add the rejections and any pending `borderline` lines at the end:

```
Rejections:
<for each rejected hunk: file:line, the rejected new text, and the reason>
Pending:
<for each borderline deletion awaiting the user: file:line and its old text, or "none">
```

Start one `comment-editor` agent for each part, with the prompt of the template.

## 6. Judge each hunk

An editor replies with `DONE` and any `WHY` items for changed code that lacks a rationale comment, and it provides no reasons for its edits.
Judge each edit from its old text and its new text alone, because a reason from the author of an edit argues for the edit.
Ignore any explanation of edits beyond `DONE` and the `WHY` items in the report.

1. Run `tersely check --comments-only <worktree>`, and reject each hunk that changes code.
   The command lists each line where the worktree differs from its base in more than comments.
   Reject each hunk that changes a comment outside the part or outside the scope too.
   From the worktree root, run `tersely check --min-severity suggestion --suppressions-location <a path that does not exist>` on the files of the part.
   Compare with the same check on the base, and reject each hunk that introduces an error not present at that text on the base.
   If a hunk adds a directive or changes a line that a directive covers before or after, check that file from the worktree root.
   Run `tersely check --ignore-directives --min-severity suggestion --suppressions-location <a path that does not exist>` on that file.
   Each finding of a rule of the directive on a line that the directive covers is a finding that it hides.
   Reject the hunk unless every hidden finding is wrong, including any old finding that the directive hid before.
2. Read the diff of the worktree with `git -C <worktree> diff --word-diff`.
   Read each changed comment block whole with the code that it describes.
3. First reject any hunk that drops a fact or why, removes text an enabled documentation lint requires, or breaks a remaining sentence or meaning.
   If whether a deleted line carries a fact is unclear, reject the hunk rather than classifying it as `borderline`.
   Otherwise, classify any deletion that depends on a language convention or a project preference as `borderline`.
   An example is a doc comment a language style guide expects on a public item when no rule document or project lint decides it.
   For each `borderline` deletion, record the old block and the proposed block after that deletion and any repair it needs.
   If the same hunk also has an unrelated form edit, record that edit as a rejection to apply yourself in item 6.
   Approve any other hunk only if each of these is true:
   - In an inline comment, the deleted text states only what the code does or how, or a history that does not explain why.
   - In a doc comment, the deleted text only repeats the signature, states a history that does not explain why, or documents a self-explanatory test.
     No enabled documentation lint requires the deleted text, as "Which comments stay" below says.
   - The new text retains the meaning of the old text, as the checklist below says.
   - Each sentence of the new text has the form of the rules, or of the defaults below where the rules say nothing.
     A stop after a phrase does not make a sentence.
   - The new text allows only one reading, and no sentence of it contradicts another.
   - The new text adds no name that the list of terms replaces, unless the name means another thing there.
   - The new text puts no prose in aligned columns, such as a table.
     A directive that retains a table states why the text must be a table, and the table contains data, not prose.
   - No line break of the new text leaves a last line of one to three words, unless the old text has the same line.
   - Each claim of the new text is true for the code.
   - After a deletion, no remaining sentence of the comment block breaks, as the item "After each deletion" in "Which comments stay" below says.
     Compare the whole old block with the whole new block in the worktree, also the lines that the hunk does not show.
   - The new text follows each principle above, also where this list names no way to break it.
     A passing check is no reason to approve.
4. Write a verdict for each hunk: `file:line approve`, `file:line borderline: <reason>`, or `file:line reject: <reason>`.
   These verdicts are the record of the review, so do not skip one.
5. Undo each rejected hunk and each `borderline` hunk in the worktree, together with any separate hunk that only repairs a `borderline` deletion.
   Then read again each block that an undone hunk touched, because the undone hunk can have contained the repair of a deletion.
   If a deletion in that block now breaks a remaining sentence, undo it and each change that the editor made for it.
   Change the verdict of each hunk that this reading undoes to a rejection, and retain each `borderline` verdict.
   Repeat until no block breaks.
   If an approved change remains, apply it to your files with `git -C <worktree> diff --binary | git apply --3way`, and stage each changed file.
   If it reports a conflict, retain the approved text of each side, stage the file, and check it again.
   If the two cannot both stay, retain the text that you applied first, and report the other.
6. Apply any unrelated form edit that you split from a `borderline` hunk, and stage the file.
   If 10 or fewer other hunks are rejected, or at most a tenth of the hunks, fix their comments yourself, and stage the file.
   `git apply --3way` of the next part fails on a file whose text differs from the index.
   Otherwise, remove the worktree, stage the files again, and create a new worktree as above.
   Refresh the base errors on the updated files of the part with `tersely check --min-severity suggestion --suppressions-location <a path that does not exist>` before the second round.
   Find the lines of the part and of each `borderline` block again, because the approved hunks of item 5 can move them.
   Send the rejections and any `borderline` blocks as `Pending` lines to a new editor there.
   A part receives one new editor at most, so it runs at most 2 rounds.
   After the second round, fix the comment yourself and stage the file, or retain the old text.
7. Remove the worktree.
   Outside Orca, run `git worktree remove --force <worktree>`.
   In Orca, end the worker as the `orchestration` skill of Orca says.
   Then remove its worktree with `<orca> worktree rm --worktree path:<worktree> --force` and delete its temporary branch with `git branch -D <branch>`.

If you recorded any `borderline` deletions, show each old block and proposed block to the user.
For each approved deletion, apply that deletion and its repair to the current text of the block.
Then verify that no remaining sentence breaks, and stage the file.
If an approved deletion removes a history of this change, such as `// Now uses a map.`, and the history matters, put it in the commit message.

Judge each `WHY` item that an editor reported:
- If the code choice is obvious, or if a comment or name already states its reason, drop the item and note why in the report.
- If the choice is not obvious and the change or this session already shows the verified reason, write that comment by the rules above.
  Stage the file, and include each new rationale comment in the scope of steps 7 and 8.
- If the reason is unclear or requires a decision from the user, ask the user before committing.
  If the user defers it, insert the line of principle 7 above the code and stage the file.
  The user can resolve that marker later with `tersely-find-rationale`.

## 7. Reduce the errors to zero

A pre-commit hook or CI can check whole files, so check each code file of the commit.

1. Run `tersely check --fix` on the code files of the commit.
   Undo each fix outside the scope.
2. Run `tersely check` on the code files of the commit, and fix each error in the scope.
   An editor leaves an error that needs a fact that its code does not show, such as the reason of an expectation.
   Provide the fact from the change that the commit contains, or ask the user.
   An error that the suppressions file records does not count.
3. If an error is outside the scope, ask the user whether to widen the scope.
   The other choice is to run `tersely check --suppress-all <file>...` on the commit's code files after you fix every scope error.
   Then stage the suppressions file.
4. If the suppressions file records more errors than remain, run `tersely check --prune-suppressions <file>...` on the commit's code files, and stage that file.
5. Run the format check and the lints of the project again with the commands from "Load the rules and choose the agents".
   A comment after code that grows can cause the formatter to split the line of code.
   Fix or undo each comment edit that introduces a failure absent from the output recorded in "Load the rules and choose the agents".
6. If an approved change can affect behavior or tests, such as an example in a doc comment, run the tests again.

A warning or a suggestion marks a candidate.
Change the comment only if it breaks a rule.
After the last fix, run `tersely check` on the code files of the commit, then stage the fixes of this step.

## 8. Read the scope

Read each comment block of the scope in its final text with the code that it describes, as its last reader.
Fix each sentence that breaks a principle, the rules or the defaults, including any old fault that an editor left untouched.
A deletion that depends on a language convention or a project preference stays for the user to decide, as in step 6.
After any edit, run the checks of step 7 again on the changed files, and stage them.

## 9. Report

In the reply before the commit, name these things:

- The rule documents that you used, or that you used the defaults, and the enabled documentation lints that you found
- The model and effort of the `comment-editor` agents
- The verdict of each hunk, with the reason of each rejection and the user's decision on each `borderline` deletion
- Each `WHY` item reported by an editor and its outcome (comment added, dropped, answered by the user, or marked with principle 7)
- The output of the last run of `tersely check` and of the project's format and lint checks
- What you added to the commit message
- If the user stashed edits in step 1, name the stash and note that `git stash pop` can conflict in comments that this review edited
- Anything that you were not able to check

## Which comments stay

In an inline comment, delete each sentence that says what the code does or how it does it, and retain the why.
The why is what the code cannot say: a reason, a constraint, a warning, or an outside fact.

- A sentence that appears to describe how can contain a why.
  Extract the why from such a sentence, and rewrite it.
- A cost, such as a complexity, a count of allocations or a size in bytes, is a why if it explains a choice.
  For example, `Each term costs a few comparisons.` explains why a short sum merges in place.
  Retain its unit and its scope.
- Delete a history of the code, unless it explains why the code is as it is.
  The history can be of the change that the commit contains, such as `// Now uses a map.`.
  It can also be of earlier versions, such as `// This was a list before 0.3.`.
  However, retain a rejected alternative and its reason, the measurement behind a choice, and an attempt that failed.
  They prevent the next reader from returning to the obvious approach.
  A measurement retains its conditions or its source.
- The reader of a doc comment is a caller who does not read the code, so what the item does is its content.
  A doc comment first says what its item is or what it does.
  Delete a doc comment that only repeats the signature of its item, such as its name, parameters, return type, public fields, or enclosing type.
  Retain a doc comment that adds a fact the signature omits, such as a unit, precondition, boundary case, side effect, error condition, or type.
  Retain a tag that a type checker or a linter reads, such as a typed `@param` of LuaCATS, JSDoc or PHPDoc.
  If the project enables a documentation lint, such as `missing_docs` or `exported`, retain each doc comment or tag that the lint requires.
  If any prose sentence or section of a doc comment stays, its first sentence stays too.
- A test whose name says which case it checks needs no doc comment.
  Otherwise, its doc comment says only what the name cannot say, such as why the test uses its input.
- Read a phrase, such as `A small instance for testing.`, as the full sentence that it means.
  If that sentence says only what the code says, such as the name or the type of its item, delete the phrase.
  Otherwise retain it for its claim.
  A heading of Markdown and a cell of a table are not such phrases, so this rule does not apply to them.
- A module or file doc comment is a doc comment, not a plain file header.
  Examples are `//!` in Rust, a module docstring in Python, `// Package ...` in Go, and `/** @file */` in Doxygen.
  Its sentences follow the rules of a doc comment above.
- A plain file header comment stays only for the usage of a script, the source of ported code, or a caution for the file.
- A license or copyright notice stays as it is.
  Any line that a tool reads, such as a directive, an encoding line or a `@generated` marker, stays as it is too.
- After each deletion, read the comment block that remains from its first line, as a reader who never saw the deleted text.
  If the first sentence is deleted, the next sentence becomes the first one, and no sentence before it introduces its subject.
  A remaining sentence breaks if one of these is true:
  - A word depends on other text for its meaning, and the reader cannot find that subject, set, contrast or step without doubt.
    The word also breaks if it now points to another subject than before.
    For example, the deletion of the middle sentence of `The backup cache is small. The primary cache holds live entries. It is capped.` moves the cap to the backup cache.
    The reader looks in the remaining block and in the code that the block describes.
    For a doc comment, that code is the name and the signature of its item.
    For an inline comment, it is the code that the comment describes.
    Such words are pronouns (`it`, `they`), possessives (`its`, `their`) and `the` with a noun (`the rows`, `the other end`).
    `This`, `that`, `these`, `those` and `such` are such words when they precede a noun or occur alone.
    `Then`, `so`, `otherwise`, `instead`, `also`, `too`, `above` and `below` are such words only when their condition, reason or counterpart is outside their own sentence.
  - The sentence is false without the deleted text.
  - The sentence was the reason or the premise of the deleted text, and the reader no longer finds what it is the reason for.
    For example, the deletion of `The flag changes only after the transfer.` from `The flag changes only after the transfer. The writes route by the flag.` leaves a reason without its conclusion.
  - The sentence now describes other code, such as the declaration below instead of the code that the deleted text named.
  - The sentence stays in a doc comment whose first sentence is deleted.
  A deletion is allowed only if each remaining sentence is still correct after it, with the allowed rewrites.
  Otherwise, the deleted text stays.
- If the decision is unclear, retain the comment, because a deleted warning costs more than a redundant line.

<!-- tersely-off[table]: each row pairs a phrase with the text that replaces it. -->
| Old text | New text |
|---|---|
| `// Loop over the rows and add up the widths.` | (deleted) |
| `// The rows of the table.` before `std::vector<Row> rows;` | (deleted) |
| `// Copy the buffer before the call, because the callback can free it.` | `// The callback can free the buffer.` |
| `// Retry up to 3 times. The server drops the first request after a restart.` | `// The server drops the first request after a restart.` |
| `// The server closes an idle connection after 30 s.` | (stays) |
| `"""Return the name."""` under `def _name(self) -> str:` | (deleted) |
| `` /// Returns the byte offset of the first non-blank character from `at`. `` before `size_t skip_blanks(std::string_view text, size_t at)` | (stays) |
| `// Ends that are not integers.` `// The functions that take such ends match exactly.` | (is not deleted as it is, because `such ends` refers to the first sentence) |

<!-- tersely-on -->

## The meaning checklist

A rewrite retains the meaning of the old text.
Each of these things stays as it was:

- A condition, a purpose and a cause.
  "So that" states a purpose, and "so" states a result.
  The cause and the effect are not swapped.
- A hypothesis.
  If a `would` states a hypothesis, state its condition with "If" or "Without" when the text or the code specifies it.
  Otherwise retain the `would` and the hypothesis as they are.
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
  A new subject, such as the subject of a passive that becomes active, names the actor that the old text or the code specifies.
  Check each new subject against that place, and do not name an actor that neither specifies.
- The thing that each pronoun, possessive and `the` with a noun points to.
  `This`, `that`, `these`, `those` and `such` point to a thing too, when they precede a noun or occur alone.
  A split, a new subject or a moved clause can point the word to another thing.
  You can write the name of the thing in place of the word, such as `the result of insertAll`.
  For example, after `insertAll stops at the first key that repeats.`, the sentence `Its result is ignored here.` does not become `This constructor ignores its result.`, because `its` can name the constructor.
- The relation between the parts of a sentence that you split.
  A connective, such as "because" or "so", retains it.
  No piece of the old sentence remains as a fragment.

Two changes look like fixes but change the meaning:

- A relative clause, such as `where two columns share their type`, narrows a noun.
  It is not a condition, so it remains after its noun.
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
  In a plain comment, `aligned` reports such text, because no rule of prose reads it.
  In a doc comment, `table` reports a table for the same reason.
  Write a list without an indent instead.
  An item can name its subject, and a nested list below it contains the full sentences about that subject.
  For example:

  ```
  # These checks are off everywhere:
  # - `modernize-use-trailing-return-type`
  #   - It is only for style.
  #   - The code convention is Google style.
  ```

  Put code in a fence of three backticks, or after a `$ ` prompt for a command, because an indent marks no code.
  In a doc comment, its doc tool determines what is code, such as a block after `::` in a Python docstring.
  Retain a table only if its rows and columns are data, such as the output of a program, and not prose.
  Put it between `tersely-off[aligned]: <why the text must be a table>` and `tersely-on`.
  In a doc comment, the directive names `table` in place of `aligned`.
- One fact per sentence, condition before statement, at most 25 words per sentence, and no two sentences on one line.
- An exception of another linter, such as `// NOLINTNEXTLINE(check)`, has its reason on its own line or in a comment right above it.
  That comment is a plain comment on a line of its own, and not a doc comment or another directive.
  If the line of the exception is too long, move its reason to such a comment.
  The reason of a Tersely directive stays on the line of the directive.
  Every Tersely directive except `tersely-on` needs a rule list, a colon, and a reason of at least three words after the colon.
  `tersely-on` accepts no rule list and no reason.
- Active voice where the old text or the code names the actor and the actor matters.
  If neither names the actor, if the actor does not matter, or if the object matters more than the actor, a passive is correct.
- Allowed modal verbs only (`can`, `will`, `must`).
- American spelling, no contractions, no semicolons, no em dashes, no idiomatic phrasal verbs.
- Use a short verb of Old English origin, such as `give`, `take`, `hold`, `keep`, `make`, `get`, `go`, `put` or `let`, only in its literal sense.
  Where such a verb is figurative or allows two readings, use the Latinate verb with the exact meaning.
  Examples are `contain`, `produce`, `accept`, `retain`, `obtain`, `place` and `remove`.
  A plain style does not require these short verbs, because a precise Latinate verb is clearer in a technical text.
  For example, `This list holds the names.` becomes `This list contains the names.`.
- `is not X` denies a classification, and `is no X` stresses an absence, so a classification uses `is not X`.
- English in ASCII.
  Backticks can contain a character outside ASCII.
- A name of code goes in the mark that the doc format of the comment recommends for code.
  Examples are backticks in Markdown and `{@code ...}` in Javadoc.
  A plain comment uses backticks.
- Each noun tells the reader which thing it names.
  A generic noun, such as `opener`, `closer` or `marker`, adds its thing, as in `comment opener`, `list marker` or `the opener of a level`.
