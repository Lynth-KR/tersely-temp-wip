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

{{include:documents/principles}}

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

{{include:load-rules}}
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

{{include:check-output}}
Copy errors into a prompt in the default format, because each of its lines contains its complete message.

## 3. Choose the agents

{{include:target/models}}
{{include:target/models-doc-review}}

Use the answer about `doc-checker` for each later run in the session, as the answer about the models.

{{include:target/start-agents}}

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
{{include:worktrees}}

## 6. Send a rewriter to each worktree

Supply each part with the errors in its lines from step 5.
For each file, read the `terms` of its effective configuration, or "none".
If the terms differ between files of a part, supply them by file in the rewriter prompt.

{{include:documents/rewriter-prompt}}

## 7. Judge each hunk

{{include:documents/judge}}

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

{{include:documents/meaning}}

## The form

{{include:documents/form-defaults}}
