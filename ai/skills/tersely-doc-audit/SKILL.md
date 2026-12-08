---
name: "tersely-doc-audit"
description: "When a request asks you to check, audit or polish existing Markdown documents, use this skill. It polishes about 1,000 lines of prose in one run, together with the user, and keeps the content of the author and the structure of each document. If the user agrees, a checker agent first reports each claim that the code contradicts, and the user decides each fix. Then a manager for each region has rewriters fix the form by the rules, and you bring the errors to zero. To polish the Markdown of a change before its commit, use tersely-doc-review. For the comments of code, use tersely-audit."
---

# tersely-doc-audit: polish existing Markdown documents with the user

A request names Markdown documents or folders, and asks you to check or polish them.
The audit polishes the form, and the content, the order and the scope of each document stay as the author wrote them.
To polish the Markdown of a change before its commit, use the `tersely-doc-review` skill.

{{include:documents/principles}}

The user answers for the documents, so the audit runs with the user.
Follow these limits:

- A run covers about 1,000 lines of prose, in regions of about 400 lines.
  Count the lines outside fences, tables and front matter.
  The user answers the questions of a run, and you read each document of the scope in Stage 4.
  Refuse a larger run, and offer to split the request into several runs.
- A run takes whole documents.
  Only a document of more than 1,000 lines of prose goes into several runs, split between its sections.
- Refuse a request to finish the audit alone, such as while the user sleeps.
- Ask the user the questions of the plan, and wait for the answer.
- At the end of each stage, ask the user only the items that need the decision of the user, and wait for the answer.
  Write the rest to the folder of the run, and start the next stage.
  With a tool that asks the user a question, use it.
  Without one, list the questions, and end your turn.
- Check each text that you wrote or rewrote before you ask the user to approve it.
  Put it in place in its file, pass the text of the file to `<the check command of the run> - --stdin-filename <its file>`, and fix each error of your text.
- Never commit.

Each step leaves an artifact, and you treat a step without its artifact as not done.

## Load the rules

{{include:load-rules}}
   Of these documents, use the rules for prose and for Markdown, and not the rules only for comments.
   The artifact is the list of the rule documents that you use, or a line that says that you use the defaults.

{{include:check-output}}

## Plan the run with the user

If the index has an unmerged path, ask the user to resolve it before the audit.

1. The scope holds each Markdown document that the request names, and each one in a folder that it names, whole.
   In a named folder, take the files that Git tracks and the untracked files that Git does not ignore.
   Do not edit a document outside the scope.
   A document that a tool generates, such as a reference built from code, is no part of the scope.
   Skip it, and tell the user which source the tool builds it from.
   The user can polish that source in another run: with `tersely-audit` if it is code, or with this skill if it is Markdown.
   If no document remains in the scope, report that and end.
   The documents of the scope have no change since `HEAD`, because Stage 4 compares with `HEAD`.
   If one has a change, ask the user to commit or stash it before the run.
2. Make the folder of the run, `.tersely/audit/<the date and the time, such as 2026-12-04-1530>` in the root of the repository.
   If that folder exists, add a numeric suffix that gives the run a new folder.
   If `.tersely/.gitignore` does not exist, write `*` to it, so git ignores the records and the project's `.gitignore` stays as it is.
   The folder keeps the record of each stage, so the user can read it after the run.
   The check command of the run is the command that runs Tersely in this project, with `--suppressions-location <the folder>/none.json`.
   No such file exists, so the check reports each error of the scope, also an old one that the suppressions file records.
   The audit fixes the old errors of its scope too.
   Run `<the check command of the run> --min-severity suggestion <path>...` on the scope in the default format.
   Write the output to `findings.txt` in the folder of the run.
   Find the formatter of the project for Markdown in its CI or its hooks, such as Prettier or mdformat.
   The format check of the run prints the lines that the formatter changes, so a manager can match them with the hunks.
   A check such as `prettier --check` names only the files, so run the formatter to its output and compare, such as `prettier <file> | diff -u <file> -`.
   If the formatter breaks Markdown at a width, `LineBreak` and the formatter fight over each line.
   Then tell the user to set `markdown-line-length` to that width, or to stop the formatter from breaking lines.
3. Split the scope into regions of about 400 lines of prose.
   A region is one document, several small documents, or a part of a large document.
   Split a document between sections, and record each section's title and place among the headings.
   The fixes of Stage 1 and Stage 2 move the lines, so Stage 3 finds the lines of each region again.
4. Read the scope for the terms that it uses.
   If the documents give one thing two or more names, choose one name.
   The name that the code uses comes first.
   If the configuration of Tersely holds `terms`, start from them.
   A name of another thing is not another name, so the list does not hold it.
5. Ask the user these questions in one turn:
   - The regions, with the files, the lines and the number of lines of prose of each
   - The list of terms, such as `row (not record, entry)`
   - The format check, or that the project has none
   - Whether a `doc-checker` agent checks the claims of each region against the code
   - The models and the efforts of the agents, as below

{{include:models}}
This skill has three kinds of agent:

- `doc-checker` checks the claims of one region against the code.
  The choices are Opus 5.5 (high), Sonnet 5.5 (high or medium) and Gemini 4 Hydrogen (high).
  Recommend a stronger model for code that is hard to read.
- `doc-manager` judges the rewrites of one region in place of you, so it runs on your model and your effort.
  Do not ask about it, and use another model only if the user asks for one.
- `doc-rewriter` rewrites the prose of one part by the rules.
  The choices are Haiku 5.5, Sonnet 5.5, Gemini 4 Hydrogen and GPT 6.2 Luna, at low or medium effort.

{{include:start-agents}}

The artifact is the answer of the user: the regions, the terms, the format check and the checker.
Keep the models in the session, and not in the artifact.

Before Stage 1, run the format check that the user agreed on, if any, on the files of the scope.
Write its output to `format.txt` in the folder of the run, because Stage 4 compares with it.

Before Stage 1, write the list of terms to each Tersely configuration that applies to the scope.
Use `[terms]` in `.tersely.toml` or `[tool.tersely.terms]` in `pyproject.toml`.
If a file in the scope has no Tersely configuration, create `.tersely.toml` at the root.
Then `Terms` reports each old name, in the scope during the run and everywhere in later commits.
In the scope, the agents rename it.
Where the old name means another thing, the finding is wrong, and the agents keep the name with a directive that gives the reason.

## Stage 1: Check the claims

Skip this stage if the user did not choose a `doc-checker`, and write that to `claims.txt` in the folder of the run.

1. Start one `doc-checker` agent for each region, all at once.
   It changes nothing, so it needs no worktree.
   Start the prompt of each checker with this template:

   ```
   You are the checker of the claims of one region. Follow the instructions of your agent file.

   Lines to read:
   <for each file: the path, lines <first>-<last>>
   ```

   Give a checker nothing beyond the template.
2. For each claim that a checker reports, read the code that it names.
   For a missing name, run the same searches with the same paths, and check that they cover each place where the project defines its names.
   Keep only the reports that the code confirms, because an agent that only reports can invent a problem.
3. Write each report to `claims.txt`, with your verdict: confirmed, or not confirmed and why.
   If no checker reports a claim, record that in `claims.txt`.
4. Ask the user how to fix each confirmed claim.
   The content belongs to the author, and the wrong side can be the code.
5. Write the fix that the user gives, and leave the other claims as they are.
   Note each fix in `claims.txt`.

The artifact is `claims.txt`, with the answer of the user for each confirmed claim.

## Stage 2: Fix the layout

Run `tersely check --fix` on the files of the scope.
A safe fix changes only the spaces and the line breaks of Markdown.
Read the diff of the fixes, and undo each fix that changes the meaning.

## Stage 3: Rewrite the prose

1. Find the current lines of each region by its documents and the place of its sections among the headings.
   Run `<the check command of the run> --min-severity suggestion <path>...` on the scope in the default format.
   Keep the output for each region, because the prompt of each manager takes it.
   If the run has a format check, run it on the same files, and keep its output for each region too.
2. Stage the files of the scope and the configuration files that you changed with `git add <file>...`.
   Then take the base with `base=$(git stash create)`, so that the agents check with the same configuration as you.
   If it prints nothing, use `HEAD` as the base.
3. Make a folder for the output of each region in the folder of the run.
4. Start one `doc-manager` agent for each region, all at once, with your model and your effort, or with the model that the user asked for.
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
   Then find the lines of each region again by its documents and its sections, because a patch can move them.
   A patch can change the title of a heading, so find a section by its place among the headings too.
   Run the check command of the run on the files of each region.
   Each error in the lines of a region is one that its manager reports as remaining.
   Each hunk of its patches has a line in its `final.txt`.
   If not, send the region back to its manager with what is missing.
6. Handle each item that a manager reports:
   - A hunk that still fails, or a sentence that still breaks a rule: fix the sentence yourself, or keep the old text.
   - A hunk whose meaning the manager cannot judge: judge it with the checklist below.
   - An error that needs a fact: keep it for the question to the user.
   - A heading whose error stays because a link points to its anchor: keep it for the question to the user, as the defaults below say.
7. Write the number of hunks that each manager approved and rejected to `stage3.txt` in the folder of the run.
   Add each item of step 6, with what you did about it.
   Then ask the user each fact that an error needs, and about each heading that a link keeps, if any.

The artifact is `stage3.txt`, the `final.txt` and the `verdicts.txt` of each region, and the answer of the user.

## Stage 4: Bring the errors to zero

1. Run `tersely check --fix` on the files of the scope, and undo each fix that changes the meaning.
2. Read each document of the scope in its final text.
   The managers judged the regions, and you judge the scope again as its last reader.
   Fix each sentence that breaks a principle, the rules or the defaults, with the facts that the user gave.
   If a fix needs a fact that the document does not give, keep a question for the user.
   Note each sentence that you fix, with the principle or the rule that it broke, in `stage4.txt` in the folder of the run.
   These notes show what the managers missed, and a kind that repeats shows a gap in the instructions of the manager.
3. Run `<the check command of the run>` on the files of the scope, and fix each error that the facts at hand allow.
   Keep each error that needs a fact for the questions of step 8.
   Keep the error of a heading that a link points to for those questions too, as the defaults below say.
   If the run has a format check, run it on the same files.
   Fix each change that it reports and that `format.txt` does not report.
   Run the checks of this step again after each fix.
4. A warning or a suggestion marks a candidate.
   Change the text only if it breaks a rule.
5. If the suppressions file records more errors than remain, run `tersely check --prune-suppressions`.
6. Run `tersely check --same-structure <path>...` on the scope, so you know that only prose changed since `HEAD`.
   A place that it reports is one of these, or a mistake to undo:
   - A fix of a claim that the user gave in Stage 1
   - Backticks around a name of code, a command, a path or a flag that the old text holds as plain text
   - An `ignore` directive after the text of a line, for a wrong finding, with its rule and its reason
   - An `ignore` directive on a heading that the user keeps for its links

   The change to `[terms]` of the configuration is the one other change that the run makes.
7. Run the checks of the project for its documents.
   Examples are a build of the site, a check of the links and a test of the examples.
   If a check fails because of an edit of the run, undo that edit.
   The patch of a region holds the old text of each hunk of its manager.
   You know the old text of each edit of yours.
   Keep each fix of a claim from Stage 1, and each edit that the failure does not involve.
   Then run steps 3 to 7 again on its file, and do not make the change that failed again.
8. If a question of step 2 or step 3 remains, ask the user only those questions.
   Then apply the answers, and run steps 3 to 7 again on the files that the answers change.
   Do not ask the user to review the whole diff.
   A review of hundreds of hunks becomes a rubber stamp, and you read each document in step 2.
9. Write the report below to `report.md` in the folder of the run, give it in your reply, and end.
   The user can open the diff at any time.

## Report

In the final reply, name these things:

- The rule documents that you used, or that you used the defaults, and the list of terms that you wrote to the configuration
- The regions, and the models of the agents
- Whether a `doc-checker` ran, and each confirmed claim with the fix of the user
- The folder of the run, and the items that the managers reported
- The output of the last run of the check command of the run
- The sentences that you fixed in Stage 4, by region, with the principle or the rule that each broke
- The questions of Stage 4 and the answers of the user, or that no question remained
- The command that shows the diff, such as `git diff HEAD -- <path>...`
- Anything that you were not able to check

## The meaning checklist

{{include:documents/meaning}}

## The form

{{include:documents/form-defaults}}
