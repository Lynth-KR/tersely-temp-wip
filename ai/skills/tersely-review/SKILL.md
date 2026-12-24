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

{{include:principles}}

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

{{include:load-rules}}
Each editor receives that command with `--suppressions-location <a path that does not exist>` in its prompt.

Check the project configuration for enabled documentation lints, such as `missing_docs` in Rust, `exported` of revive, or docstring rules of ruff or eslint.
Find the format check and lint checks of the project in its CI or hooks, such as `cargo fmt --check`, `ruff format --diff`, or `clang-format --dry-run`.
Run them once on the current files before step 3 and record their output so step 7 can distinguish new failures from pre-existing ones.
For each file in the scope, read the `terms` of its effective configuration, or "none".
If the terms differ between files of a part, provide them by file in the editor prompt.

{{include:check-output}}

{{include:target/models}}
{{include:target/models-review}}

{{include:target/start-agents}}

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
{{include:worktrees}}

## 5. Send an editor to each worktree

{{include:editor-prompt}}

## 6. Judge each hunk

{{include:judge}}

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

{{include:need}}

## The meaning checklist

{{include:meaning}}

## The form

{{include:form-defaults}}
