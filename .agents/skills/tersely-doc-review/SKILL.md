---
name: "tersely-doc-review"
description: "Use this skill right before each commit that adds or edits Markdown documents, also a small one. Rewriter subagents polish the prose of the change by the rules in separate git worktrees, and retain each claim and the structure. You judge each hunk of their diffs, and then `tersely check` reports no error. To polish existing documents without a commit, use the tersely-doc-audit skill. For the comments of code, use tersely-review."
---

# tersely-doc-review: polish the Markdown of a change before its commit

Load this skill right before each commit that adds or edits Markdown documents.
If a document changes after the review, review the changed parts again before the commit.
If the project installs the pre-commit hook of Tersely, that hook blocks a commit with an error.
It cannot determine whether a rewrite retains the meaning, or whether a claim is still true for the code.
This review polishes the form, retains the content of the author, and then reduces the errors to zero.
If the commit also changes the comments of code, use the `tersely-review` skill for them.

Tersely requires Markdown documents to follow these principles.
The rules, the checks and the steps below serve them.

1. The author decides what a document says, because the author wrote it for a purpose that a polish does not know.
   A polish changes the form, and it leaves the content, the scope and the order of the sections and blocks to the author.
   A gap, a poor order or a claim that the code contradicts is reported to the user, and no agent fills or moves it alone.
2. Each sentence makes a claim, so it is a full sentence with a verb.
   A phrase or a label makes no claim, and a stop after a phrase does not make a sentence.
   A heading names a section, and a cell of a data table contains data, so they can be phrases.
3. The text allows only one reading, because a reader who must guess a condition or a strength can misuse what the document describes.
   A rewrite replaces each word, modal or hedge that allows two readings, and a claim states its condition.
   A rewrite never presents a guess as a fact to remove a modal or a hedge.
4. Every document uses one form, because no rule and no review reads a text that a layout hides.
   Prose is full sentences or the items of a list, never a table.
   Code goes in a fence or in backticks.
   A table stays only if its rows and columns contain data, between `tersely-off[table]` with a reason and `tersely-on`.
   A directive states why its text must stay outside a rule, and it never hides an error that a rewrite can fix.
5. A rewrite retains each claim and invents none, because a reader treats each sentence of a document as a fact.
   It uses no more words than its claims need.
   It retains the structure of the document: its blocks, its code, the targets of its links, its HTML and its hard line breaks.
   It adds structure only in two ways.
   It puts backticks around a name of code, a command, a path or a flag, and it adds a directive for a wrong finding.
   The truth outranks the form: no agent invents a fact or drops a claim to satisfy a rule.
   If a rule asks for a guess or for the loss of a claim, the agent leaves the text.
   A judge or the user decides.
6. A passing check proves only the form that the linter reads, because the linter cannot judge truth or meaning.
   A judge reads the final text of the whole scope, and not only the diff.
   It approves only a text that follows each principle, also where the change left an old fault in place.
7. The user is accountable for the documents.
   A new fact comes from the user, or in a review from the change that the commit contains.
   The fix of each claim that the code contradicts comes from the user.
   The user also decides whether each table stays as data or becomes a list or sentences.

## 1. Set the scope

The change is each edit since `HEAD`, staged or not.
Run `git status --porcelain --untracked-files=all` at the root of the repository.
If the index has an unmerged path, ask the user to resolve it before the review.
In the two conditions below, do not count a file that an earlier `tersely-review` run staged for this commit.
If the repository has both staged edits and unstaged or untracked Markdown files, the user staged only part of the edits.
Then ask the user to stage the rest (preferred) or stash it with `git stash push --keep-index --include-untracked` before the next step.
The steps below stage each file of the scope whole, so they can stage an edit that the user excluded from the commit.
If untracked Markdown files exist and the index has no staged changes, list them and ask the user whether the commit includes them.
The scope contains each block of Markdown that the change adds or edits.
A block is a paragraph, an item of a list, a heading, a block quote or a table.
A new document is in the scope whole.
If the request sets the scope, or if the scope is unclear, agree on it with the user.
If the scope is clear, set it alone.
Do not edit a block outside the scope.
The comments of code are not part of the scope, because the `tersely-review` skill reviews them.
If the scope has no Markdown block to review, report that and end.

## 2. Load the rules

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
Each rewriter receives that command with `--suppressions-location <a path that does not exist>` in its prompt.
Of these documents, use the rules for prose and for Markdown, and not the rules only for comments.

Find the Markdown formatter and document checks of the project in its CI or hooks.
Examples are Prettier, mdformat, link checks, a site build and a test of the examples.
Use a form that changes no file and prints the lines that the formatter changes, such as `prettier <file> | diff -u <file> -`.
Run them once on the current files before step 4, and record their output.
Remove only the build artifacts that this run created.
If the formatter breaks Markdown at a width, `ambiguous-sentence-boundary` and the formatter conflict on each line.
Then ask the user before step 4 whether to set `document-line-length` to that width, or to disable line breaking in the formatter.
If the answer changes a configuration file, stage it with the scope's files, and record the output again.

Run each check that you read with `--format grouped`.
That format prints the path of each file once.
A message that repeats within one file appears once, as a note at the end of that file, such as `[1]`.
If the check command does not know the format, use the default format.
Copy errors into a prompt in the default format, because each of its lines contains its complete message.

## 3. Choose the agents

At the first run of this skill in a session, ask the user which model and which effort each kind of agent uses.
Ask before the first agent starts.
Name each kind and its job, and recommend a model for each, unless this skill says to recommend none.
In Antigravity alone, list the models that `invoke_subagent` accepts in this session, including concrete model and effort options.
A model of another company, such as Claude or GPT, is a choice only in Orca.
Use the answer for each later run in the session.
Do not choose a model yourself or save the answer as a preference.
If a report asks for the models of a run, record the models that the agents used.
This skill has two kinds of agent:

- `doc-checker` checks the claims of the scope against the code.
  It reads the code of each claim, so it costs more than the rewrite.
  Ask the user whether it runs.
  In Orca, recommend no model, because no measurement favors one.
  In Antigravity alone, present the model and effort options from `invoke_subagent`, and recommend none.
- `doc-rewriter` rewrites the prose by the rules.
  In Orca, recommend no model, because no measurement favors one.
  In Antigravity alone, present the model and effort options from `invoke_subagent`, and recommend none.

Use the answer about `doc-checker` for each later run in the session, as the answer about the models.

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

## 4. Check the claims

If the user chose a `doc-checker`, start one for the scope, with this prompt:

```
You are the checker of the claims of one part. Follow the instructions of your agent file.

Lines to read:
<for each file: the path, lines <first>-<last>>
```

It changes nothing, so it needs no worktree.
For each claim that it reports, read the code that it names, and retain only the reports that the code confirms.
For a missing name, run the same searches with the same paths, and check that they cover each place where the project defines its names.
An agent that only reports can invent a problem.
Ask the user how to fix each claim that you confirm, because the content belongs to the author.
The wrong side can be the code.
Write the fix that the user provides.

If no `doc-checker` runs, read the scope and report each claim that the change of this commit makes false.
Ask the user how to fix each such claim, and write the fix that the user provides.

## 5. Make a worktree for each part

Find the blocks of the scope at their current lines, because the fixes of step 4 can move them.
Split the scope into parts of at most 100 lines of prose.
Split between blocks, never inside a list, a table, a block quote or a fence.
A longer block that you cannot split forms a part of its own.
Run `tersely check --min-severity suggestion --suppressions-location <a path that does not exist>` on the scope's Markdown files in the default format before starting rewriters.
Step 7 compares each worktree against that output to detect new errors.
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

## 6. Send a rewriter to each worktree

Supply each part with the errors in its lines from step 5.
For each file, read the `terms` of its effective configuration, or "none".
If the terms differ between files of a part, supply them by file in the rewriter prompt.

Start the prompt of each rewriter with this template, and complete each field.
Give the rewriter nothing beyond the template, such as what a change does or why a sentence is there.
The rewriter reads the document as the next reader does, with the text and nothing else.
In Orca, write `the folder where you start` as the worktree and use repository-relative file paths.

```
You are the rewriter of the documents of one part. Follow the instructions of your agent file.

Worktree: <the path of the worktree, or "the folder where you start" in Orca>
Lines to read:
<for each file: the path in the worktree, lines <first>-<last>>
Rules:
<the path of each rule document, or "tersely defaults">
Check command:
<the command that runs `tersely check` in this project, with the options that this skill names>
Terms:
<the list of terms, or "none">
Errors:
<each error of the part, as the check command printed it>
```

In a second round, the errors are those of the check after the undo, and the rejections are at the end:

```
Rejections:
<for each rejected hunk: file:line, the rejected new text, and the reason>
<for each sentence that no hunk changed and that still breaks a rule: file:line, its text, and the reason>
```

Start one `doc-rewriter` agent for each part, with the prompt of the template.

## 7. Judge each hunk

A rewriter replies only that it finished, and it provides no reasons.
Judge each change from its old text and its new text alone, because a reason from the author of a change argues for the change.
Ignore any explanation beyond the completion signal in the report.

1. Run `tersely check --same-structure <worktree>`, and read each place that it reports.
   The command lists each line where a Markdown file of the worktree differs from its base in more than prose.
   A change of the structure can be only one of these two:
   - Backticks around a name of code, a command, a path or a flag that the old text contains as plain text
   - A new `tersely-ignore` directive after the text of a line, for a wrong finding, with its rule and its reason

   Reject each hunk with another change of the structure, also if the hunk contains one of the two.
   Reject each hunk that changes a line outside the lines of the part too.
   Reject each hunk that changes a line of a table, including cell text.
   From the worktree root, run `tersely check --min-severity suggestion --suppressions-location <a path that does not exist>` on the files of the part in the default format.
   Compare with the same check on the base, and reject each hunk that introduces an error not present at that text on the base.
   If a hunk adds a directive or changes a line that a directive covers before or after, check that file from the worktree root.
   Run `tersely check --ignore-directives --min-severity suggestion --suppressions-location <a path that does not exist>` on that file.
   Each finding of a rule of the directive on a line that the directive covers is a finding that it hides.
   Reject the hunk unless every hidden finding is wrong, including any old finding that the directive hid before.
2. Read the diff of the worktree with `git -C <worktree> diff --word-diff`.
3. If a hunk changes the text of a heading, search the repository for links to its anchor, such as `#the-old-heading`.
   Reject the hunk if such a link exists.
   Check whether the edit changes the anchor of another heading.
   Reject the hunk if a link points to such an anchor.
   Retain the error of such a heading for the question to the user, as the defaults below say.
4. Approve a hunk only if each of these is true:
   - Each claim of the old text stays in the new text, and the new text adds no claim.
   - The new text retains the meaning of the old text, as the checklist below says.
   - Each sentence of the new text has the form of the rules, or of the defaults below where the rules say nothing.
     A stop after a phrase does not make a sentence.
   - The new text allows only one reading, and no sentence of it contradicts another.
   - The new text adds no name that the list of terms replaces, unless the name means another thing there.
   - The new text follows each principle above, also where this list names no way to break it.
     A passing check is no reason to approve.
5. Write a verdict for each hunk: `file:line approve`, or `file:line reject: <reason>`.
   These verdicts are the record of the review, so do not skip one.
6. Undo each rejected hunk in the worktree.
   Then compare each block that contains an undone hunk with its old text, and undo each other hunk that now drops or repeats a claim.
   Change the verdict of each hunk that this reading undoes to a rejection, and repeat until each block retains its claims.
   If an approved change remains, apply it to your files with `git -C <worktree> diff --binary | git apply --3way`, and stage each changed file.
   If it reports a conflict, retain the approved text of each side, stage the file, and check it again.
   If the two cannot both stay, retain the text that you applied first, and report the other.
7. If 10 or fewer hunks fail, or at most a tenth of the hunks, fix their text yourself, and stage the file.
   `git apply --3way` of the next part fails on a file whose text differs from the index.
   Otherwise, remove the worktree, stage the files again, and create a new worktree as above.
   Refresh the base errors on the updated files of the part with `tersely check --min-severity suggestion --suppressions-location <a path that does not exist>` in the default format.
   Find the lines of the part again, because the approved hunks of item 6 can move them.
   Send the errors in those lines and the rejections to a new rewriter there.
   A part receives one new rewriter at most, so it runs at most 2 rounds.
   After the second round, fix the text yourself and stage the file, or retain the old text.
8. Remove the worktree.
   Outside Orca, run `git worktree remove --force <worktree>`.
   In Orca, end the worker as the `orchestration` skill of Orca says.
   Then remove its worktree with `<orca> worktree rm --worktree path:<worktree> --force` and delete its temporary branch with `git branch -D <branch>`.

## 8. Reduce the errors to zero

A pre-commit hook or CI can check whole files, so check each Markdown file of the commit.

1. Run `tersely check` on the Markdown files of the commit, and fix each error in the scope.
   A rewriter leaves an error that needs a fact that the document does not provide, such as the reason of an expectation.
   Provide the fact from the change that the commit contains, or ask the user.
   Ask the user about the error of a heading that a link points to, as the defaults below say.
   For each `table` error in the scope, propose wrapping a data table in `tersely-off[table]` and `tersely-on` with a reason.
   For a prose table, propose rewriting it as a list or sentences.
   Apply each table change only after the user approves it, as "The form" below says.
   An error that the suppressions file records does not count.
2. If an error is outside the scope, ask the user whether to widen the scope.
   The other choice is to run `tersely check --suppress-all <file>...` on the commit's Markdown files after you fix every scope error.
   Then stage the suppressions file.
3. If the suppressions file records more errors than remain, run `tersely check --prune-suppressions <file>...` on the commit's Markdown files, and stage that file.
4. Run the format check and document checks again with the commands from "Load the rules".
   Remove only the build artifacts that this run creates.
   Fix or undo each edit of this review that introduces a failure absent from the output recorded in "Load the rules".
   Retain each claim fix that the user approved in step 4.
   If a check rejects such a fix, ask the user.

A warning or a suggestion marks a candidate.
Change the text only if it breaks a rule.
After the last fix, run `tersely check` on the Markdown files of the commit, then stage the fixes of this step.

## 9. Read the scope

Read each block of the scope in its final text, as its last reader.
Fix each sentence that breaks a principle, the rules or the defaults, including any old fault that a rewriter left untouched.
After any edit, run the checks of step 8 again on the changed files, and stage them.

## 10. Report

In the reply before the commit, name these things:

- The rule documents that you used, or that you used the defaults
- The model and effort of each agent that ran (`doc-rewriter`, and `doc-checker` if used)
- Whether a `doc-checker` ran, and each claim that the code contradicts with the fix of the user
- The verdict of each hunk, with the reason of each rejection
- Each `table` error in the scope with the decision of the user, if any
- The output of the last run of `tersely check` and of the project's format and document checks
- If the user stashed edits in step 1, name the stash and note that `git stash pop` can conflict in files that this review edited
- Anything that you were not able to check, noting when no `doc-checker` ran that you checked only claims this change can make false

## The meaning checklist

A rewrite retains the meaning of the old text.
Each of these things stays as it was:

- A condition, a purpose and a cause.
  "So that" states a purpose, and "so" states a result.
  The cause and the effect are not swapped.
- A hypothesis.
  If a `would` states a hypothesis, state its condition with "If" or "Without" when the document specifies it.
  Otherwise retain the `would` and the hypothesis as they are.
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
  A new subject, such as the subject of a passive that becomes active, names the actor that the document specifies.
  Check each new subject against that place in the document, and do not name an actor that the document does not specify.
- The thing that each pronoun, possessive and `the` with a noun points to.
  `This`, `that`, `these`, `those` and `such` point to a thing too, when they precede a noun or occur alone.
  A split, a new subject or a moved clause can point the word to another thing.
  You can write the name of the thing in place of the word, such as `the output of the build`.
  For example, after `The build writes a report to the cache.`, the sentence `Delete it to start again.` does not become `Delete the cache to start again.`, because `it` names the report.
- The relation between the parts of a sentence that you split.
  A connective, such as "because" or "so", retains it.
  No piece of the old sentence remains as a fragment.
- The thing that a sentence points to in another part of the document, such as `the steps above` or `the next section`.
  A rewrite that moves or splits the sentence retains it in a place where that thing is still above it or next to it.

Two changes look like fixes but change the meaning:

- A relative clause, such as `where two columns share their type`, narrows a noun.
  It is not a condition, so it remains after its noun.
- A sentence that states one relation between several things states one fact.
  Do not split it.

## The form

The tersely defaults for documents:
- Full sentences, each with a verb and a stop at its end.
  A stop after a phrase does not make a sentence.
- A heading names a section, so it can be a phrase without a stop.
- Write a phrase as the full sentence that it means, and add no claim.
  For example, `Support for Windows and macOS.` under the heading of a tool becomes `The tool supports Windows and macOS.`.
- A list after a sentence that ends with a colon continues that sentence, so its items can be phrases without a stop.
  All items of one list end in the same way.
- An item that names a subject can contain a nested list with the full sentences about that subject.
- Never place prose in a table, because `table` reports every Markdown or HTML table and no rule of prose reads its cells.
  Rewrite a table of prose, such as descriptions or reasons, as a list or full sentences.
  An item can name its subject, and a nested list below it contains the full sentences about that subject.
  Retain a table only if its rows and columns contain data, such as numeric measurements or program output, and not prose.
  A cell of a data table can be a phrase.
  Place such a table between `<!-- tersely-off[table]: <reason> -->` and `<!-- tersely-on -->`, each on a line of its own.
  Change no text inside any table, including a table between `tersely-off[table]` and `tersely-on`, except a table change that the user approves.
  A rewriter leaves every table untouched because `--same-structure` does not compare cell text and changing a table alters document structure.
  The main agent proposes the fix and applies it only after the user approves.
- One fact per sentence, the condition before the statement, at most 25 words per sentence, and no two sentences on one line.
- Active voice where the document names the actor and the actor matters.
  A passive is correct if the document does not name the actor, or if the actor does not matter.
  It is correct too if the object matters more than the actor.
  Do not search the code for the actor, because a document that names what only the code shows becomes dependent on the code.
- Allowed modal verbs only (`can`, `will`, `must`).
- American spelling, no contractions, no semicolons, no em dashes, no idiomatic phrasal verbs.
  The check recognizes only a list of British spellings and phrasal verbs, so look for the others too.
- Use a short verb of Old English origin, such as `give`, `take`, `hold`, `keep`, `make`, `get`, `go`, `put` or `let`, only in its literal sense.
  Where such a verb is figurative or allows two readings, use the Latinate verb with the exact meaning.
  Examples are `contain`, `produce`, `accept`, `retain`, `obtain`, `place` and `remove`.
  A plain style does not require these short verbs, because a precise Latinate verb is clearer in a technical text.
  For example, `This list holds the names.` becomes `This list contains the names.`.
- `is not X` denies a classification, and `is no X` stresses an absence, so a classification uses `is not X`.
- English in ASCII.
  Backticks can contain a character outside ASCII.
- A name of code, a command, a path and a flag go in backticks.
- Each noun states which thing it names.
  A generic noun, such as `opener`, `closer` or `marker`, adds its thing, as in `comment opener`, `list marker` or `the opener of a level`.
  Add the thing only if the document specifies it.
- Retain the code, the targets of links and images, the HTML, the front matter and the hard line breaks as they are.
  The text of a link is prose, so it can change, but its target stays.
- The text of a heading changes only to fix an error, because a link can point to its anchor.
  If a link points to its anchor, or to the anchor of another heading that the change moves, the heading stays as it is.
  Its error is reported to the user, who decides whether to change the heading with each link to its anchor, or to retain the heading.
  The question names the links that a search of the repository finds.
  It also says that a search finds no link from outside the repository, such as one in a release note.
  A heading that the user retains receives a `tersely-ignore` directive, whose reason states that the user retains the heading for its links.
  Put that directive right after the last word of the heading, with no space before it.
  A space remains in the text of the heading, and a renderer can derive the anchor from that text.
- In Markdown, place a directive for one line as `tersely-ignore` after the text of its line.
  Every Tersely directive except `tersely-on` needs a rule list, a colon, and a reason of at least three words after the colon.
  `tersely-on` accepts no rule list and no reason.
  An example is `You should restart. <!-- tersely-ignore[modals]: the line quotes a style guide. -->`.
  A directive on a line of its own splits a paragraph, a list or a block quote.
  On a line that ends with a hard line break, put the directive before the two spaces or the backslash.
- A directive suppresses each finding of its rules on its line.
  So before you add one, fix each true finding of the rules that it names on that line.
  If a true finding of a rule remains there because its fix needs a fact, name no directive for that rule on that line.
  Then a wrong finding of that rule on that line remains too, until the user provides the fact.
- Join or break a line with a directive by hand only if each finding that the directive hides remains on its line.
  No other finding of its rules can move to that line either.
