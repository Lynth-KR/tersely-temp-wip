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

{{include:documents/principles}}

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

{{include:load-rules}}
   Of these documents, use the rules for prose and for Markdown, and not the rules only for comments.

{{include:check-output}}

## 3. Choose the agents

{{include:models}}
This skill has two kinds of agent:

- `doc-checker` checks the claims of the scope against the code.
  It reads the code of each claim, so it costs more than the rewrite.
  Ask the user whether it runs, and recommend Sonnet 5.5 at medium effort for it.
- `doc-rewriter` rewrites the prose by the rules.
  Recommend Haiku 5.5 at low effort for it.

Use the answer about `doc-checker` for each later run in the session, as the answer about the models.

{{include:start-agents}}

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
{{include:worktrees}}

## 6. Send a rewriter to each worktree

Run `tersely check --min-severity suggestion` on the Markdown files of the scope in the default format.
Give each part the errors in its lines.
For each file, use the terms of its effective configuration, or "none".
If the terms differ between files of a part, give its rewriter the terms by file.

{{include:documents/rewriter-prompt}}

## 7. Judge each hunk

{{include:documents/judge}}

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

{{include:documents/meaning}}

## The form

{{include:documents/form-defaults}}
