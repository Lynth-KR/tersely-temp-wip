---
name: "tersely-audit"
description: "When a request asks you to check, audit or clean the comments of existing code, and the code stays as it is, use this skill. It audits about 1,000 lines of comments in one run, together with the user. Two deleter agents judge each region on their own. You judge each proposed deletion, and reject each one that loses a fact, is unclear, or breaks the rest. If the user delegates clear deletions, you apply them and ask about borderline deletions and contradictions. Otherwise, you ask about clear deletions too. Then a manager for each region has rewriters fix the form by the rules, and you reduce the errors to zero. Code whose choice is not obvious and whose reason no comment states receives the line of principle 7 for the user to resolve later with `tersely-find-rationale`. To review the comments of a change before its commit, use tersely-review."
---

# tersely-audit: audit the comments of existing code with the user

A request names files or folders, and asks you to check or clean their comments.
The code stays as it is.
To review the comments of a change before its commit, use the `tersely-review` skill.
To investigate and resolve `needs-rationale` lines after an audit, use the `tersely-find-rationale` skill.

{{include:principles}}

The user takes full responsibility for the code that an AI produces, so the audit runs with the user.
Follow these limits:

- A run covers about 1,000 lines of comments, in regions of about 400 lines.
  The user decides each question and each borderline deletion of a run, and each clear deletion unless the user delegates clear deletions to you.
  You also read each comment of the scope in Stage 4.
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

{{include:load-rules}}
The artifact is the list of the rule documents that you use, or a line that says that you use the defaults.

{{include:check-output}}
Copy errors into a prompt in the default format, because each of its lines contains its complete message.

## Plan the run with the user

If the index has an unmerged path, ask the user to resolve it before the audit.

1. List the code files that the request names or that are in its folders.
   In a named folder, include the files that Git tracks and the untracked files that Git does not ignore.
   Use those files as the paths of the audit.
   The scope contains every comment, doc comment and docstring of those files.
   Do not edit a comment outside the scope.
   If the scope contains no comment, report that and end.
2. Create the folder of the run, `.tersely/audit/<the date and the time, such as 2026-12-04-1530>` in the root of the repository.
   If that folder exists, add a numeric suffix so that the run has a new folder.
   If `.tersely/.gitignore` does not exist, write `*` to it, so git ignores the records and the project's `.gitignore` stays as it is.
   The folder contains the record of each stage, so the user can read it after the run.
   The check command of the run is the command that runs `tersely check` in this project, with `--suppressions-location <the folder>/none.json`.
   No such file exists, so the check reports each error of the scope, also an old one that the suppressions file records.
   The audit fixes the old errors of its scope too.
   Run `<the check command of the run> --min-severity suggestion <path>...` on the scope in the default format.
   Write the output to `findings.txt` in the folder of the run.
   The findings of Stage 1 come from it, and the prompt of each deleter contains them.
   Find the format check of the project in its CI or its hooks, such as `clang-format --dry-run`, `ruff format --diff`, `cargo fmt --check` or `gofmt -d`.
   It prints the lines that the formatter changes, so a manager can match them with the hunks.
   Also check the project configuration and root files for enabled documentation lints.
   Examples are `missing_docs` in Rust, `exported` of revive, and docstring rules of ruff or eslint.
   Stage 1 passes these lints to each deleter.
3. Split the scope into regions of about 400 lines of comments.
   A region is one file, several small files, or a part of a large file.
   Split a file between comment blocks, never inside a doc comment or a docstring.
   Name each region by its files.
   Name a region in a part of a file by the line of code before it and the line of code after it.
   Use the start or the end of the file where there is no such code.
   The code stays, so you can find the region again after the deletions.
   If two regions have the same code around them, record where they split.
   Use the diffs of the deletions and fixes to find that split again.
4. Read the comments of the scope for the terms that they use.
   If the comments use two or more names for one thing, choose one name.
   The name that the code uses has priority.
   If the configuration of Tersely contains `terms`, start from them.
   A name of another thing is not another name, so the list does not contain it.
5. Ask the user these questions in one turn:
   - The regions, with the files, the lines and the number of comment lines of each
   - The list of terms, such as `row (not record, entry)`
   - The format check, or that the project has none
   - The models and the efforts of the agents, as below
   - Whether two deleters cover each region with every angle, or one more agent checks the truth of the claims in each region
   - Whether you apply clear deletions on your own (including single-deleter deletions), or ask the user to approve every clear and borderline deletion

   If the tool cannot accept all these questions at once, ask them over several calls, and never merge two questions into one option.

{{include:target/models}}
{{include:target/models-audit}}

{{include:target/start-agents}}

The artifact is the answer of the user: the regions, the terms and the choices.
Keep the models in the session, and not in the artifact.

Before Stage 1, run the format check that the user agreed on, if any, on the files of the scope.
Write its output to `format.txt` in the folder of the run, because Stage 4 compares with it.

Before Stage 1, write the list of terms to each Tersely configuration that applies to the scope.
Use `[terms]` in `.tersely.toml` or `[tool.tersely.terms]` in `pyproject.toml`.
If a file in the scope has no Tersely configuration, create `.tersely.toml` at the root.
Then `terms` reports each old name, in the scope during the run and everywhere in later commits.
In the scope, the agents rename it, or retain it with a directive that states the reason.

## Run the four stages

Read each stage file right before that stage starts.
Read a stage file again if a summary of the session dropped it.

1. For Stage 1 (decide the deletions), read `{{target_dir}}/skills/tersely-audit/stage1.md` and follow it.
2. For Stage 2 (fix the blanks), run `tersely check --fix` on the files of the scope.
   A safe fix changes only blanks in comments, such as the blank after the marker of a comment.
3. For Stage 3 (rewrite the comments), read `{{target_dir}}/skills/tersely-audit/stage3.md` and follow it.
4. For Stage 4 (reduce the errors to zero), read `{{target_dir}}/skills/tersely-audit/stage4.md` and follow it.

## The form

{{include:form-defaults}}
