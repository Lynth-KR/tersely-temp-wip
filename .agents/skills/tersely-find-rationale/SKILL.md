---
name: "tersely-find-rationale"
description: "When a request asks you to find or resolve the reasons behind `needs-rationale` lines or unplaced items of `rationale.txt`, or when the user accepts that offer after `tersely-audit`, use this skill. It checks the code, its callers, its tests, commit history and upstream tool sources first, and runs mutation experiments in a temporary worktree only when the outcome changes the conclusion. It drafts rule-checked comments for verified reasons, asks the user to approve those replacements and answer what remains, and separates any code or test change from comment edits."
---

# tersely-find-rationale: find the reasons of non-obvious code with the user

A request names files, folders or an audit folder, and asks you to resolve the lines of principle 7 (`needs-rationale`) or unplaced items of `rationale.txt`.
Unlike `tersely-audit`, this skill can run experiments and discuss code changes with the user.
To audit existing comments without changing code, use the `tersely-audit` skill.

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

Follow these limits:

- Draft a reason only when code, tests, commit messages or an experiment establish it.
  When they do not, never propose a guess to the user, because an approved guess becomes a false fact.
- Delete a line of principle 7 only with the user's approval.
  Delete it when the user approves the replacement, instructs you to delete it, or chooses a code change that removes the choice.
- Check each drafted comment before you present it to the user for approval.
  Insert it into a copy of its file, pass that text to `<the check command of the run> - --stdin-filename <its file>`, and fix each error of the comment.
- Run any mutation build or experiment in a temporary git worktree, so uncommitted edits in the main worktree stay untouched.
- Separate any code change, code removal or new test from comment edits, and run the tests of the project after it.
- Never commit.

## Load the rules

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

Run each check that you read with `--format grouped`.
That format prints the path of each file once.
A message that repeats within one file appears once, as a note at the end of that file, such as `[1]`.
If the check command does not know the format, use the default format.

## Collect the items and confirm the scope

1. Find the format check of the project in its CI or its hooks, such as `clang-format --dry-run`, `ruff format --diff`, `cargo fmt --check` or `gofmt -d`.
2. Determine the folder, paths, check command and initial format output of the run:
   - If this run continues a `tersely-audit` run or the request names an audit folder under `.tersely/audit/`:
     - Use that audit folder for logs and summaries.
     - Use the code paths of that audit scope, as recorded in its `report.md`, not the audit folder itself.
     - Use the check command of that audit, which passes `--suppressions-location <audit folder>/none.json`.
     - Reuse its `format.txt` as the initial format output if the project has a format check.
   - Otherwise (a standalone run):
     - Create `.tersely/rationale/<the date and the time, such as 2026-12-04-1530>` in the root of the repository.
       If that folder exists, add a numeric suffix so that the run has a new folder.
       If `.tersely/.gitignore` does not exist, write `*` to it, so git ignores the records.
     - Use the requested code files or folders, or the repository if the request names none.
     - Use `tersely check` as the check command of the run, so the project's suppressions file continues to hide unrelated old errors.
     - If the project has a format check, run it on the scope before any edit, and write its output to `format.txt`.
3. Run `<the check command of the run> --select needs-rationale --min-severity warning <path>...` on the scope paths.
   If the run uses an audit folder that contains `rationale.txt`, read its `Choice` and `Loss` entries and its unplaced items too.
   If neither list has an item, report that and end.
4. For a standalone run, show the list of found items to the user and ask to confirm the scope before investigating or running experiments.
5. Check whether any unplaced item in `rationale.txt` lacks a single copy of its code (by file, holder, first line and place).
   For each such item, present its file, choice, loss, holder, first line, place and cause.
   Ask the user which code it names before investigating it.
   If the user does not know, note that in `rationale.txt` and skip the item.

## Investigate before asking the user

For each item whose code is identified, investigate the reason in this order without modifying the main worktree:

1. Read the code, its callers and its tests.
   If they establish the reason without doubt, draft the replacement comment and note the source (code or test).
   An example is a test that fails without the code.
2. Otherwise, read the messages of the commits that added or changed the code, with `git log -L` or `git log -S`.
   If a commit message states the reason, draft the replacement comment and note the commit.
3. Otherwise, determine what happens without the code.
   First read the code, its callers and the sources of the tools that it uses, and find the case that the code handles.
   Determine from that reading whether the case can occur.
   A run that finds no difference is no evidence that the case cannot occur, so only the reading decides that.
   Before each run, determine how each possible result changes your conclusion, and skip a run whose result changes nothing.
   - If the code follows another tool, read the source of that tool at the version that the code or its comment names.
   - For any mutation build or measurement, create a temporary git worktree in a new folder outside the repository.
     Do not stage tracked files, because that alters the user's index.
     In one shell call, set `base=$(git stash create)` if tracked target files have uncommitted code changes, else `HEAD`, and run `git worktree add --detach <new temporary folder> "$base"`.
     If `git stash create` prints nothing, use `HEAD` as `base`, and copy any untracked target file into the worktree if needed.
   - In that worktree, build a version without the code or with its simpler alternative, and run the project tests.
   - Provide both builds with inputs that produce the case, and compare their final output.
     A large sample of real inputs can contain the case, but an equal output on it shows nothing.
   - If the choice saves time or memory, measure each version, and state the conditions of each measurement.
   Write the logs and a summary to the folder of the run.
   Remove the temporary worktree, the builds and any temporary experiment outputs afterwards.
   If a test fails or the output changes without the code, that effect is the reason.
   Draft the replacement comment and note the experiment as its source.
   If no existing test fails without the code, record a proposal to add a regression test apart from comment edits.
   Otherwise, record what the reading found for the user, and present no equal output as evidence.

Check every drafted comment from steps 1 to 3 with `<the check command of the run> - --stdin-filename <its file>`, and fix each error before asking the user to approve it.
Do not delete any line of principle 7 yet.

## Resolve the items with the user

1. First, if steps 1 to 3 produced drafted comments for verified reasons, present them together to the user.
   For each item, show its file, holder, first line (and place if any), source (code, test, commit or experiment), drafted comment and any regression-test proposal.
   Ask the user to approve replacing the lines of principle 7 (or inserting comments for unplaced items) with these drafts.
   Apply only the items that the user approves:
   - For a placed line, delete the line of principle 7 with each line that it wraps to.
     Write the approved comment in the comment that describes the code.
     If none does, write a new comment where the line was.
   - For an unplaced item, write the approved comment in the comment that describes the code.
     If none does, write a new comment above the statement, and above any attached comment, decorator, attribute or directive.
   - Run `<the check command of the run>` on each changed file, and fix each error in the comments that you wrote or edited.
     Do not edit unrelated comments.
     If the project has a format check, run it too and fix each change that `format.txt` does not report.
2. Next, process each remaining placed line that `<the check command of the run> --select needs-rationale --min-severity warning <path>...` lists, one at a time.
   - Run that command again after each change, because later line numbers shift.
   - Present its `Choice` and `Loss` from `rationale.txt`, or read them from the code if no entry exists.
     Present what step 3 found from reading the code and upstream sources as facts about what the code does, not as a proposed reason.
   - Ask the user for the reason, or whether to change or remove the code.
     Do not propose an unverified reason, because an approved guess becomes a false fact.
   - If the user does not know the reason, retain the line and continue with the next item.
   - If the user provides a reason or instructs you to delete it, delete the line of principle 7 and any wrapped lines.
     If the user provided a reason, write it in the comment that describes the code.
     If none does, write a new comment where the line was.
   - Run `<the check command of the run>` on its file, and fix each error in the comments that you wrote or edited.
     Do not edit unrelated comments.
     If the project has a format check, run it too and fix each change that `format.txt` does not report.
3. Then process each remaining unplaced item of `rationale.txt`, one at a time.
   - Present its file, `Choice`, `Loss`, holder, first line, place, cause and what step 3 found (as facts, not a proposed reason).
   - Ask the user for the reason, or whether to change or remove the code.
   - If the user does not know, note that in `rationale.txt` and continue with the next item.
   - If the user provides a reason, write it in the comment that describes the code.
     If none does, write a new comment above the statement, and above any attached comment, decorator, attribute or directive.
   - Run `<the check command of the run>` and the format check on its file.
     Fix each error in the comments that you wrote or edited, and each format change that `format.txt` does not report.
4. After all comment edits pass the checks above, apply any regression test, code change or code removal that the user chose.
   If a code removal or code change removes the non-obvious choice, delete its line of principle 7 as well.
   Run `<the check command of the run>`, the format check and the tests of the project after those edits.
   List them in a separate section of the report so the user can commit them apart from comment edits.

## Report

In the final reply, state these things:

- The rule documents that you used, or that you used the defaults of Tersely
- The folder of the run
- Each item that you resolved, with the source of its reason: the code, the test, the commit, the experiment or the user
- In a separate section, any regression test, code change or code removal that the user chose, and the result of the tests
- The output of `<the check command of the run> --select needs-rationale --min-severity warning <path>...` on the scope
- Any unplaced items that remain in `rationale.txt`
- Anything that you were not able to check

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
