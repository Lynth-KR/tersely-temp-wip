---
name: "tersely-find-rationale"
description: "When a request asks you to find or resolve the reasons behind `needs-rationale` lines or unplaced items of `rationale.txt`, or when the user accepts that offer after `tersely-audit`, use this skill. It checks the code, its callers, its tests, commit history and upstream tool sources first, and runs mutation experiments in a temporary worktree only when the outcome changes the conclusion. It drafts rule-checked comments for verified reasons, asks the user to approve those replacements and answer what remains, and separates any code or test change from comment edits."
---

# tersely-find-rationale: find the reasons of non-obvious code with the user

A request names files, folders or an audit folder, and asks you to resolve the lines of principle 7 (`needs-rationale`) or unplaced items of `rationale.txt`.
Unlike `tersely-audit`, this skill can run experiments and discuss code changes with the user.
To audit existing comments without changing code, use the `tersely-audit` skill.

{{include:principles}}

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

{{include:load-rules}}

{{include:check-output}}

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

{{include:form-defaults}}
