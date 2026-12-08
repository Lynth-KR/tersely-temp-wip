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

{{include:principles}}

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

{{include:load-rules}}

{{include:check-output}}

## 3. Check what the comments claim

You know what the change of the code does, and an editor does not.
Read each comment of the scope, and fix each claim that the code does not make true.

Then run `tersely check --fix` on the files of the scope.
Read the diff of the fixes, and undo each fix outside the scope and each fix that changes the meaning.

## 4. Make a worktree for each part

Split the scope into parts of at most 100 lines of comments.
Do not split one comment block, such as a doc comment or a docstring, between two parts.
{{include:worktrees}}

## 5. Send an editor to each worktree

{{include:editor-prompt}}

## 6. Judge each hunk

{{include:judge}}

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

{{include:need}}

## The meaning checklist

{{include:meaning}}

## The form

{{include:form-defaults}}
