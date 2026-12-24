---
name: "tersely-doc-audit"
description: "When a request asks you to check, audit or polish existing Markdown documents, use this skill. It polishes about 1,000 lines of prose in one run, together with the user, and retains the content of the author and the structure of each document. If the user agrees, a checker agent first reports each claim that the code contradicts, and the user decides each fix. Then a manager for each region has rewriters fix the form by the rules, and you reduce the errors to zero. To polish the Markdown of a change before its commit, use tersely-doc-review. For the comments of code, use tersely-audit."
---

# tersely-doc-audit: polish existing Markdown documents with the user

A request names Markdown documents or folders, and asks you to check or polish them.
The audit polishes the form, and the content, the order and the scope of each document stay as the author wrote them.
To polish the Markdown of a change before its commit, use the `tersely-doc-review` skill.

{{include:documents/principles}}

The user is accountable for the documents, so the audit runs with the user.
Follow these limits:

- A run covers about 1,000 lines of prose, in regions of about 400 lines.
  Count the lines outside fences, tables and front matter.
  The user answers the questions of a run.
  You read each document of the scope in Stage 3.
  Refuse a larger run, and offer to split the request into several runs.
- A run covers whole documents.
  Only a document of more than 1,000 lines of prose is split across several runs, between its sections.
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
Copy errors into a prompt in the default format, because each of its lines contains its complete message.

## Plan the run with the user

If the index has an unmerged path, ask the user to resolve it before the audit.

1. The scope contains each Markdown document that the request names, and each one in a folder that it names, whole.
   In a named folder, include the files that Git tracks and the untracked files that Git does not ignore.
   Do not edit a document outside the scope.
   A document that a tool generates, such as a reference built from code, is not part of the scope.
   Skip it, and tell the user which source the tool builds it from.
   The user can polish that source in another run: with `tersely-audit` if it is code, or with this skill if it is Markdown.
   If no document remains in the scope, report that and end.
   The documents of the scope have no change since `HEAD`, because Stage 3 compares with `HEAD`.
   If one has a change, ask the user to commit or stash it before the run.
2. Create the folder of the run, `.tersely/audit/<the date and the time, such as 2026-12-04-1530>` in the root of the repository.
   If that folder exists, add a numeric suffix so that the run has a new folder.
   If `.tersely/.gitignore` does not exist, write `*` to it, so git ignores the records and the project's `.gitignore` stays as it is.
   The folder contains the record of each stage, so the user can read it after the run.
   The check command of the run is the command that runs `tersely check` in this project, with `--suppressions-location <the folder>/none.json`.
   No such file exists, so the check reports each error of the scope, also an old one that the suppressions file records.
   The audit fixes the old errors of its scope too.
   Run `<the check command of the run> --min-severity suggestion <path>...` on the scope in the default format.
   Write the output to `findings.txt` in the folder of the run.
   Find the formatter of the project for Markdown in its CI or its hooks, such as Prettier or mdformat.
   The format check of the run prints the lines that the formatter changes, so a manager can match them with the hunks.
   A check such as `prettier --check` lists only the files, so let the formatter print its output and compare, such as `prettier <file> | diff -u <file> -`.
   If the formatter breaks Markdown at a width, `ambiguous-sentence-boundary` and the formatter conflict on each line.
   Then tell the user to set `document-line-length` to that width, or to disable line breaking in the formatter.
3. Split the scope into regions of about 400 lines of prose.
   A region is one document, several small documents, or a part of a large document.
   Split a document between sections, and record each section's title and place among the headings.
   The fixes of Stage 1 move the lines, so Stage 2 finds the lines of each region again.
4. Read the scope for the terms that it uses.
   If the documents use two or more names for one thing, choose one name.
   The name that the code uses has priority.
   If the configuration of Tersely contains `terms`, start from them.
   A name of another thing is not another name, so the list does not contain it.
5. Ask the user these questions in one turn:
   - The regions, with the files, the lines and the number of lines of prose of each
   - The list of terms, such as `row (not record, entry)`
   - The format check, or that the project has none
   - Whether a `doc-checker` agent checks the claims of each region against the code
   - The models and the efforts of the agents, as below

   If the tool cannot accept all these questions at once, ask them over several calls, and never merge two questions into one option.

{{include:target/models}}
{{include:target/models-doc-audit}}

{{include:target/start-agents}}

The artifact is the answer of the user: the regions, the terms, the format check and the checker.
Keep the models in the session, and not in the artifact.

Before Stage 1, run the format check that the user agreed on, if any, on the files of the scope.
Write its output to `format.txt` in the folder of the run, because Stage 3 compares with it.

Before Stage 1, write the list of terms to each Tersely configuration that applies to the scope.
Use `[terms]` in `.tersely.toml` or `[tool.tersely.terms]` in `pyproject.toml`.
If a file in the scope has no Tersely configuration, create `.tersely.toml` at the root.
Then `terms` reports each old name, in the scope during the run and everywhere in later commits.
In the scope, the agents rename it.
Where the old name means another thing, the finding is wrong, and the agents retain the name with a directive that states the reason.

## Run the three stages

Read each stage file right before that stage starts.
Read a stage file again if a summary of the session dropped it.

1. For Stage 1 (check the claims), read `{{target_dir}}/skills/tersely-doc-audit/stage1.md` and follow it.
2. For Stage 2 (rewrite the prose), read `{{target_dir}}/skills/tersely-doc-audit/stage2.md` and follow it.
3. For Stage 3 (reduce the errors to zero), read `{{target_dir}}/skills/tersely-doc-audit/stage3.md` and follow it.

## The form

{{include:documents/form-defaults}}
