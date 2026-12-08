---
name: "tersely-audit"
description: "When a request asks you to check, audit or clean the comments of existing code, and the code stays as it is, use this skill. It audits about 1,000 lines of comments in one run, together with the user. Two deleter agents judge each region on their own. A sentence that both delete goes only if you agree, and only if the user agrees too or hands that agreement to you. A sentence that only one deletes goes only if it breaks nothing and the user approves it. Then a manager for each region has rewriters fix the form by the rules, and you bring the errors to zero. Code whose choice is not obvious and whose reason no comment gives gets a fixed line for the user to answer later. To review the comments of a change before its commit, use tersely-review."
---

# tersely-audit: audit the comments of existing code with the user

A request names files or folders, and asks you to check or clean their comments.
The code stays as it is.
To review the comments of a change before its commit, use the `tersely-review` skill.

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

The user takes full responsibility for the code that an AI makes, so the audit runs with the user.
Follow these limits:

- A run covers about 1,000 lines of comments, in regions of about 400 lines.
  The user decides each deletion and each question of a run, and you read each comment of the scope in Stage 4.
  Refuse a larger run, and offer to split the request into several runs.
- Refuse a request to finish the audit alone, such as while the user sleeps.
- Ask the user the questions of the plan, and wait for the answer.
- At the end of each stage, ask the user only the items that need the decision of the user, and wait for the answer.
  Write the rest to the folder of the run, and start the next stage.
  With a tool that asks the user a question, use it.
  Without one, list the questions, and end your turn.
- Check each comment that you wrote or rewrote before you ask the user to approve it.
  Examples are the fix of a contradiction and the fix of a failed hunk.
  Put it in place in the text of its file, pass that text to `<the check command of the run> - --stdin-filename <its file>`, and fix each error of the comment.
- Never commit.

Each step leaves an artifact, and you treat a step without its artifact as not done.

## Load the rules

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
   The artifact is the list of the rule documents that you use, or a line that says that you use the defaults.

Run each check that you read with `--format grouped`.
It names each file once.
A message that a file repeats goes once to a note at the end of that file, such as `[1]`.
If the check command does not know the format, use the default format.
Copy errors into a prompt in the default format, because each of its lines holds its whole message.

## Plan the run with the user

If the index has an unmerged path, ask the user to resolve it before the audit.

1. List the code files that the request names or that are in its folders.
   In a named folder, take the files that Git tracks and the untracked files that Git does not ignore.
   Use those files as the paths of the audit.
   The scope holds every comment, doc comment and docstring of those files.
   Do not edit a comment outside the scope.
   If the scope holds no comment, report that and end.
2. Make the folder of the run, `.tersely/audit/<the date and the time, such as 2026-12-04-1530>` in the root of the repository.
   If that folder exists, add a numeric suffix that gives the run a new folder.
   If `.tersely/.gitignore` does not exist, write `*` to it, so git ignores the records and the project's `.gitignore` stays as it is.
   The folder keeps the record of each stage, so the user can read it after the run.
   The check command of the run is the command that runs Tersely in this project, with `--suppressions-location <the folder>/none.json`.
   No such file exists, so the check reports each error of the scope, also an old one that the suppressions file records.
   The audit fixes the old errors of its scope too.
   Run `<the check command of the run> --min-severity suggestion <path>...` on the scope in the default format.
   Write the output to `findings.txt` in the folder of the run.
   The findings of Stage 1 come from it, and the prompt of each deleter takes them.
   Find the format check of the project in its CI or its hooks, such as `clang-format --dry-run`, `ruff format --diff`, `cargo fmt --check` or `gofmt -d`.
   It prints the lines that the formatter changes, so a manager can match them with the hunks.
3. Split the scope into regions of about 400 lines of comments.
   A region is one file, several small files, or a part of a large file.
   Split a file between comment blocks, never inside a doc comment or a docstring.
   Name each region by its files.
   Name a region in a part of a file by the line of code before it and the line of code after it.
   Use the start or the end of the file where no code stands there.
   The code stays, so you can find the region again after the deletions.
   If two regions have the same code around them, record where they split.
   Use the diffs of the deletions and fixes to find that split again.
4. Read the comments of the scope for the terms that they use.
   If the comments give one thing two or more names, choose one name.
   The name that the code uses comes first.
   If the configuration of Tersely holds `terms`, start from them.
   A name of another thing is not another name, so the list does not hold it.
5. Ask the user these questions in one turn:
   - The regions, with the files, the lines and the number of comment lines of each
   - The list of terms, such as `row (not record, entry)`
   - The format check, or that the project has none
   - The models and the efforts of the agents, as below
   - Whether two deleters cover each region with every angle, or one more agent checks the truth of the claims in each region
   - Whether the user agrees to each deletion, or hands that agreement to you and the deleters

At the first run of this skill in a session, ask the user which model and which effort each kind of agent uses.
Ask before the first agent starts.
Name each kind and its job, and recommend a model for each.
Use the answer for each later run in the session.
Do not choose a model yourself or save the answer as a preference.
If a report asks for the models of a run, record the models that the agents used.
This skill has three kinds of agent:

- `comment-deleter` decides which sentences go.
  The choices are Opus 5.5 (high), Sonnet 5.5 (high or medium) and Gemini 4 Hydrogen (high).
  Recommend a stronger model for code that is hard to read.
  Examples are template metaprogramming, low-level optimization, mixed business logic, and a large graph of objects and states.
  In Orca, recommend Opus 5.5 and Gemini 4 Hydrogen, because deleters of different companies make fewer mistakes for the same reason.
- `comment-manager` judges the rewrites of one region in place of you, so it runs on your model and your effort.
  Do not ask about it, and use another model only if the user asks for one.
- `comment-rewriter` rewrites the comments of one part by the rules.
  The choices are Haiku 5.5, Sonnet 5.5, Gemini 4 Hydrogen and GPT 6.2 Luna, at low or medium effort.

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

The artifact is the answer of the user: the regions, the terms and the choices.
Keep the models in the session, and not in the artifact.

Before Stage 1, run the format check that the user agreed on, if any, on the files of the scope.
Write its output to `format.txt` in the folder of the run, because Stage 4 compares with it.

Before Stage 1, write the list of terms to each Tersely configuration that applies to the scope.
Use `[terms]` in `.tersely.toml` or `[tool.tersely.terms]` in `pyproject.toml`.
If a file in the scope has no Tersely configuration, create `.tersely.toml` at the root.
Then `Terms` reports each old name, in the scope during the run and everywhere in later commits.
In the scope, the agents rename it, or keep it with a directive that gives the reason.

## Stage 1: Decide the deletions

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

1. Give each deleter a worktree of its own, two for each region.
2. Start two `comment-deleter` agents for each region, all at once.
   If the user chose an agent for the truth, also start a third one with `Angle: need` for the first two, and `Angle: truth` for the third.
   Start the prompt of each deleter with this template:

   ```
   You are a deleter of the comments of one region. Follow the instructions of your agent file.

   Worktree: <the path of the worktree>
   Lines to read:
   <for each file: the path in the worktree, lines <first>-<last>>
   Rules:
   <the path of each rule document, or "tersely defaults">
   Findings:
   <each finding of RestatesCode or CommentedOutCode in the region, or "none">
   ```

   If the user chose an agent for the truth, add its `Angle` line, as above, to the prompt of each agent.
   Give the agent for the truth the main worktree, because it only reads.
   Give a deleter nothing else.
3. For each region, run `tersely deletions <base> <worktree of the first deleter> <worktree of the second deleter>`.
   It prints each comment block that a deleter changed, with an ID, its old text, and the whole block that each deleter leaves.
   A `-` marks a line, so compare the sentences of the old block and of each new block.
   A line with `~` below a new block is a sentence of that block that the old block does not hold word for word.
   Case and punctuation count, and a run of spaces and line breaks counts as one space.
   A deleter only deletes, so that deleter cut or rewrote such a sentence, such as the rest of a sentence after a partial deletion.
   Check that each such sentence keeps its claim.
   A word after `+` in the header of a new block is a word that the old block does not hold.
   If it lists a changed file whose comments Tersely does not read, run `git -C <worktree> diff --word-diff <base> -- <file>` in both worktrees.
   Then read each changed comment block whole, in the base and in both worktrees.
   You keep the deletion of a sentence that both deleters delete if you agree.
   If both delete the same part of a sentence and write the rest of that sentence with different words, choose one of the two.
   A sentence that only one deleter deletes stays, unless the user approves its deletion in step 4.
   For each comment block with a deletion, build the block that remains after the deletions that you keep, from the block in your files.
   Read that block from its first line, and judge it by the rules of "Which comments stay" below.
   A deletion that breaks a remaining sentence goes only if both deleters delete that sentence too and you agree.
   Otherwise, the deleted text stays, and you read the block again.
   Judge each sentence that only one deleter deletes on the block with that deletion and the deletions that you keep.
   If its deletion breaks a remaining sentence, it stays.
4. Write each deletion that you keep to `deletions.txt` in the folder of the run.
   Do this for each block with a deletion that you keep or that you ask the user about.
   Give the old text of the block, and the new text of the whole block that step 3 built.
   For a deletion of one deleter, the new text is the block that step 3 judged it on.
   Mark each deletion in the old text.
   The new text is the whole block also when a whole sentence goes, so that each reader sees what remains.
   Deletions that go only together are one item.
   Also write one line for each deletion of one deleter that breaks a remaining sentence: what breaks and why.
   Write each `WHY` item of the reports of both deleters to `rationale.txt` in the folder of the run, as the deleter wrote it.
   Two items with the same file, the same holder and the same first line are one item, with the lines of both.
   If they give different places among the copies of the line, such as `1 of 2`, or only one gives a place, they stay two items.
   Do not judge or ask about them, because Stage 4 marks their code and the user answers them after the run.
   Then ask the user these items, if any:
   - Each deletion that you keep, with both texts of its block, unless the user handed the agreement to you
   - Each sentence that only one deleter deleted and whose deletion breaks nothing, with the old block and the block that step 3 judged it on
   - Each comment that the code contradicts, from the reports of the agents that checked the claims
5. For each block, build the block that the deletions that go leave.
   The deletions that go are those that the user approves, or that you keep if the user handed the agreement to you.
   They include each deletion of only one deleter that the user approves.
   Judge the block by the rules of "Which comments stay" below.
   If a deletion breaks a remaining sentence, restore it, with each deletion of the same item.
   Judge the block again, until it holds.
   Write each restored deletion, its reason and the final block to `deletions.txt`, and tell the user.
   Write the new text of each block into your files.
   The index keeps the base, so `git checkout -- <file>` restores the base of a file.
   Leave each comment that the code contradicts as it is, unless the user tells you what to do with it.
6. Remove the worktrees.

The artifacts are `deletions.txt` and `rationale.txt`.
Each deletion that you keep or that you ask about has the verdict of the user.
For a deletion that both deleters made, a line can say instead that the user handed the agreement to you.
Each deletion of one deleter that breaks a remaining sentence has its line of step 4.

## Stage 2: Fix the layout

Run `tersely check --fix` on the files of the scope.
A safe fix changes only the spaces and the line breaks of comments and of Markdown.
Read the diff of the fixes, and undo each fix that changes the meaning.

## Stage 3: Rewrite the comments

1. Find the current lines of each region, because the stages before can delete or move comments.
   Run `<the check command of the run> --min-severity suggestion <path>...` on the scope in the default format.
   Keep the output for each region, because the prompt of each manager takes it.
   If the run has a format check, run it on the same files, and keep its output for each region too.
2. Stage the files of the scope and the configuration files that you changed with `git add <file>...`.
   Then take the base with `base=$(git stash create)`, so that the agents check with the same configuration as you.
   If it prints nothing, use `HEAD` as the base.
3. Make a folder for the output of each region in the folder of the run.
4. Start one `comment-manager` agent for each region, all at once, with your model and your effort, or with the model that the user asked for.
   Start the prompt of each manager with this template:

   ```
   You are the manager of the rewrite of one region. Follow the instructions of your agent file.

   Region:
   <for each file: the path, lines <first>-<last>>
   Base: <the commit of the base>
   Rules:
   <the path of each rule document, or "tersely defaults">
   Check command:
   <the check command of the run>
   Format check:
   <the format check, or "none">
   Format output on the base:
   <the output of the format check on the files of the region from step 1, or "none">
   Terms:
   <the list of terms, or "none">
   Errors:
   <the errors of the region from step 1>
   Rewriters: <the model and the effort that the user chose>
   Output folder: <the folder of step 3>
   ```

5. When each manager reports, take its patches into your files, one by one, with `git apply --3way <patch>`.
   If one reports a conflict, keep the approved text of each side, stage the file, and check it again.
   If the two cannot both stay, keep the text that you took first, and report the other.
   A part with no approved change has no patch.
   Then find the lines of each region again, because a patch can move them.
   Run the check command of the run on the files of each region.
   Each error in the lines of a region is one that its manager reports as remaining.
   Each hunk of its patches has a line in its `final.txt`.
   If not, send the region back to its manager with what is missing.
6. Handle each item that a manager reports:
   - A hunk that still fails, or a comment that still breaks a rule: fix the comment yourself, or keep the old text.
   - A hunk whose meaning the manager cannot judge: judge it with the checklist below.
   - A comment that the code contradicts: keep it for the question to the user.
   - An error that needs a fact: keep it for the question to the user.
   - A candidate for a deletion: judge it by the rules of "Which comments stay" below, on the whole block after it.
     Keep each candidate that you agree with for the question to the user.
7. Write the number of hunks that each manager approved and rejected to `stage3.txt` in the folder of the run.
   Add each item of step 6, with what you did about it.
   Then ask the user these items, if any:
   - Each comment that the code contradicts
   - Each fact that an error needs
   - Each candidate for a deletion, with both texts of its block
8. The candidates that go are those that the user approves, or that you approve if the user handed the agreement to you.
   Build each block from its text in your files and these candidates.
   Judge it by the rules of "Which comments stay" below.
   If a deletion breaks a remaining sentence, restore it, and judge the block again, until it holds.
   Write each restored deletion, its reason and the final block to `stage3.txt`, and tell the user.
   Then write the block into your files.

The artifact is `stage3.txt`, the `final.txt` and the `verdicts.txt` of each region, and the answer of the user.

## Stage 4: Bring the errors to zero

1. Run `tersely check --fix` on the files of the scope, and undo each fix that changes the meaning.
2. Read each comment of the scope in its final text, together with the code that it describes.
   The managers judged the regions, and you judge the scope again as its last reader.
   Judge each claim as true or false for the code.
   Fix each comment that breaks a principle, the rules or the defaults, with the facts that the user gave.
   If a claim needs a fact outside the code or the intent of the project, keep a question for the user.
   The question states what the code does, and asks only for the fact.
   For example: "The code retries up to two times: does the caller expect at most one retry?"
   A comment that the code contradicts, and a fix that needs a deletion, are questions for the user too.
   Note each comment that you fix, with the principle or the rule that it broke, in `stage4.txt` in the folder of the run.
   These notes show what the managers missed, and a kind that repeats shows a gap in the instructions of the manager.
3. For each item of `rationale.txt`, find its code by its file, its holder and its first line.
   Compare the lines of code without a comment after them.
   An item can give a place such as `1 of 2`.
   Then the holder must have that line as many times as the second number says.
   The code starts at the copy that the first number gives, counted from the start of the holder.
   The code stays the same in an audit, so the first line is still there.
   If you find no such line, or a count other than the item gives, note that in `rationale.txt`, and put no line.
   Do the same if you find more than one and the item gives no place.
   If the user told you to delete the line of this item, put no line.
   If a comment of the final text gives a reason for its choice, note it in `rationale.txt`, and put no line.
   - A line that step 3 added before can stand there.
     If an answer of the user gave the reason, delete that line, with each line that it wraps to.
     Otherwise, leave the line, and keep the question for the user whether the line stays.
   If the line of principle 7 already marks the same choice, also from another item, put no second line.
   Otherwise, put the line of principle 7 above that code.
   Write it as a comment of the file, on a line of its own, with the indent of the code.
   - If a comment block, a decorator or an attribute stands right above the code, put the line above them.
   - Above a doc comment, leave a blank line between the two, so the line does not join the doc comment.
   - If no line above the code can hold a comment, such as above an `else` branch, put the line first inside its block.
   - If no place keeps the syntax and keeps each directive next to its code, note that in `rationale.txt`, and put no line.
     Examples are a suite of one line in Python and a macro that continues over several lines in C++.
   An item is unplaced if it gets no line because you found no single copy of its code or no place for the line.
   It is not unplaced if a line of another item marks the same choice.
   Two unplaced items of the same choice are one unplaced item, with the holders, the lines, the places and the causes of both.
4. Run `<the check command of the run>` on the files of the scope, and fix each error that the facts at hand allow.
   Keep each error that needs a fact for the questions of step 9.
   If the run has a format check, run it on the same files.
   Fix each change that it reports and that `format.txt` does not report.
   A comment after code that grows can make the formatter split the line of code, so shorten the comment or restore its old text.
   A line of principle 7 that step 3 added can still cause an error or a change of the format after a line break.
   Then keep the question for the user whether the line stays, leave the line, and continue the other fixes.
   Run the checks of this step again after each fix.
   Stop when each remaining error and new change of the format comes from such a line, or from a line that the user keeps.
   An error that waits on a question of step 9 can remain too.
5. A warning or a suggestion marks a candidate.
   Change the comment only if it breaks a rule.
   A finding of `NeedsRationale` is a line of principle 7, so it stays.
6. If the suppressions file records more errors than remain, run `tersely check --prune-suppressions`.
7. Run `tersely check --comments-only <path>...` on the scope, so you know that only comments changed since `HEAD`.
   The change to `[terms]` of the configuration is the one other change that the run makes.
8. Run the tests of the project and the checks of its CI.
   Code or a tool can read a comment by its text, such as a marker that a script finds, and `--comments-only` does not see it.
   If a check fails because of an edit to a comment, undo that edit.
   A line of principle 7 that step 3 added is the exception: leave it, and keep the question for the user whether the line stays.
   If the old text that you restore gives the reason of code that such a line marks, keep the same question.
   After an undo, run steps 4 to 8 again on its file, and do not make the edit that failed again.
9. If a question of step 2, 3, 4 or 8 remains, ask the user only those questions.
   First note in `rationale.txt` each answer about a line of principle 7, so that step 3 follows it.
   Then apply the answers, and run steps 3 to 8 again on the files that the answers change.
   If the user keeps a line that fails a check, do not ask about it again, and name the failure in the report.
   Do not ask the user to review the whole diff.
   A review of hundreds of hunks becomes a rubber stamp, and you judged each claim against the code in step 2.
10. Write the report below to `report.md` in the folder of the run, give it in your reply, and end.
   The user can open the diff at any time.

## Report

In the final reply, name these things:

- The rule documents that you used, or that you used the defaults, and the list of terms that you wrote to the configuration
- The regions, and the models of the agents
- The deletions, and who agreed to them
- The comments that the code contradicts, and what the user decided
- The folder of the run, and the items that the managers reported
- The output of the last run of the check command of the run
- The comments that you fixed in Stage 4, by region, with the principle or the rule that each broke
- The questions of Stage 4 and the answers of the user, or that no question remained
- The command that shows the diff, such as `git diff HEAD -- <path>...`
- The output of `<the check command of the run> --select NeedsRationale --min-severity warning <path>...` on the scope
- Each unplaced item of `rationale.txt`: its file, choice and loss, and the holder, first line, place and cause of each of its reports
- The offer to find the reasons of both lists with the user now
- Anything that you were not able to check

## Find the reasons with the user

If the user takes the offer, take each place that the command of the report lists, one at a time.
Run the command again after each change, because the lines of the later places move.
Give its choice and its loss from `rationale.txt`, or read them in the code if the run has no item for it.
Ask the user for the reason.
Do not offer a reason of your own, because a guess that the user approves becomes a false fact.
If the user does not know the reason, leave the line and take the next item.
Delete the line, with each line that it wraps to.
Write the reason that the user gives in the comment that describes the code.
If none does, write a new comment where the line stood.
Run the check command of the run on its file, and fix each error.
If the run has a format check, run it on the file too, and fix each new change of the format.

Then take each unplaced item of the report.
Give its file, choice and loss, and the holder, the first line, the place and the cause of each of its reports.
If step 3 found one copy of its code for none of its lines, first ask the user which code it is.
If the user does not know, note that in `rationale.txt`, and take the next item.
Ask the user for the reason.
If the user does not know the reason, note that in `rationale.txt` and take the next item.
Write the reason in the comment that describes the code.
If none does, write a new comment above the statement that holds the code.
If a comment, a decorator, an attribute or a directive stands right above that statement, put the new comment above them.
Run the same checks on its file.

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
