---
name: "tersely-doc-audit"
description: "When a request asks you to check, audit or polish existing Markdown documents, use this skill. It polishes about 1,000 lines of prose in one run, together with the user, and keeps the content of the author and the structure of each document. If the user agrees, a checker agent first reports each claim that the code contradicts, and the user decides each fix. Then a manager for each region has rewriters fix the form by the rules, and you bring the errors to zero. To polish the Markdown of a change before its commit, use tersely-doc-review. For the comments of code, use tersely-audit."
---

# tersely-doc-audit: polish existing Markdown documents with the user

A request names Markdown documents or folders, and asks you to check or polish them.
The audit polishes the form, and the content, the order and the scope of each document stay as the author wrote them.
To polish the Markdown of a change before its commit, use the `tersely-doc-review` skill.

Tersely holds Markdown documents to these principles.
The rules, the checks and the steps below serve them.

1. The author decides what a document says, because the author wrote it for a purpose that a polish does not know.
   A polish changes the form, and it leaves the content, the scope and the order of the sections and blocks to the author.
   A gap, a poor order or a claim that the code contradicts goes to the user, and no agent fills or moves it alone.
2. Each sentence makes a claim, so it is a full sentence with a verb.
   A phrase or a label makes no claim, and a stop after a phrase does not make a sentence.
   A heading names a section, and a cell of a table holds data, so they can be phrases.
3. The text reads in one way, because a reader who must guess a condition or a strength can misuse what the document describes.
   A rewrite replaces each word, modal or hedge that allows two readings, and a claim states its condition.
   A guess never becomes a fact to clear a modal or a hedge.
4. One form holds in every document, because a text that a layout hides escapes each rule and each review.
   Code goes in a fence or in backticks.
   A directive states why its text must stay outside a rule, and it never hides an error that a rewrite can fix.
5. A rewrite keeps each claim and invents none, because a reader takes each sentence of a document as a fact.
   It uses no more words than its claims need.
   It keeps the structure of the document: its blocks, its code, the targets of its links, its HTML and its hard line breaks.
   It adds structure only in two ways.
   It puts backticks around a name of code, a command, a path or a flag, and it adds a directive for a wrong finding.
   The truth outranks the form: no agent invents a fact or drops a claim to satisfy a rule.
   If a rule asks for a guess or for the loss of a claim, the agent leaves the text.
   A judge or the user decides.
6. A passing check proves only the form that the linter reads, because the linter cannot judge truth or meaning.
   A judge reads the final text of the whole scope, and not only the diff.
   It approves only a text that holds to each principle, also where the change left an old fault in place.
7. The user answers for the documents.
   A new fact comes from the user, or in a review from the change that the commit holds.
   The fix of each claim that the code contradicts comes from the user.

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

   The instruction files of the project, such as `AGENTS.md` and `CLAUDE.md`, name its rule documents: each document that they import with `@` or link to.
   Use each rule document that sets rules for comments or for prose, and each section that it points to.
   Read a rule document only if its text is not in your context.
   A platform can load an imported document when the session starts, and a summary of the session can drop a document that you read.
   Do not search for rule documents by file name.
   If no instruction file points to such a document, use the defaults of Tersely, and say so in the report.
   The project's rules take precedence over the defaults.
   The defaults hold for each point that the project's rules do not cover.
   Find the command that runs Tersely in this project: `tersely` on the PATH, or the command of the project's hook or CI, such as `uvx tersely@0.0.5`.
   Below, `tersely check` means that command, and each editor gets it in its prompt.
   Of these documents, use the rules for prose and for Markdown, and not the rules only for comments.
   The artifact is the list of the rule documents that you use, or a line that says that you use the defaults.

Run each check that you read with `--format grouped`.
It names each file once.
A message that a file repeats goes once to a note at the end of that file, such as `[1]`.
If the check command does not know the format, use the default format.
Copy errors into a prompt in the default format, because each of its lines holds its whole message.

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

At the first run of this skill in a session, ask the user which model and which effort each kind of agent uses.
Ask before the first agent starts.
Name each kind and its job, and recommend a model for each.
Use the answer for each later run in the session.
Do not choose a model yourself or save the answer as a preference.
If a report asks for the models of a run, record the models that the agents used.
This skill has three kinds of agent:

- `doc-checker` checks the claims of one region against the code.
  The choices are Opus 5.5 (high), Sonnet 5.5 (high or medium) and Gemini 4 Hydrogen (high).
  Recommend a stronger model for code that is hard to read.
- `doc-manager` judges the rewrites of one region in place of you, so it runs on your model and your effort.
  Do not ask about it, and use another model only if the user asks for one.
- `doc-rewriter` rewrites the prose of one part by the rules.
  The choices are Haiku 5.5, Sonnet 5.5, Gemini 4 Hydrogen and GPT 6.2 Luna, at low or medium effort.

Find the runtime of the session before you start an agent.
The session runs in Orca if it has the environment variable `ORCA_CLI_COMMAND` or `ORCA_TERMINAL_HANDLE`.
Otherwise it runs in Claude Code alone.

In Orca, follow the `orchestration` skill of Orca, and start each agent as a worker:

- Pass `--agent`, `--model` and `--effort` for the kind of the agent.
- Begin the spec with `Read .claude/agents/<agent>.md and follow it.`, and then give the prompt.
- A worker sends its report with `worker_done`.

In Claude Code alone, start each agent as a subagent:

- Start a subagent of the type `<agent>`, or `tersely:<agent>` if you installed Tersely as a plugin.
  Pass the model and the effort for the kind of the agent.
- Start the agents that can go at the same time in one message.
  Run them in the foreground (`run_in_background: false`), because the next step reads their work.
- If the type is not available, start a general-purpose subagent with the same model and effort.
  Begin its prompt with `Read .claude/agents/<agent>.md and follow it.`.
  Claude Code reads a new or edited agent file in the running session, but not in a folder that `--add-dir` added.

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

A rewrite keeps the meaning of the old text.
Each of these things stays as it was:

- A condition, a purpose and a cause.
  "So that" states a purpose, and "so" states a result.
  The cause and the effect do not change places.
- A hypothesis.
  If a `would` states a hypothesis, state its condition with "If" or "Without" when the document gives it.
  Otherwise keep the `would` and the hypothesis as they are.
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
  A new subject, such as the subject of a passive that becomes active, names the actor that the document gives.
  Check each new subject against that place in the document, and do not name an actor that the document does not give.
- The thing that each pronoun, possessive and `the` with a noun points to.
  `This`, `that`, `these`, `those` and `such` point to a thing too, when they stand before a noun or alone.
  A split, a new subject or a moved clause can point the word to another thing.
  You can write the name of the thing in place of the word, such as `the output of the build`.
  For example, after `The build writes a report to the cache.`, the sentence `Delete it to start again.` does not become `Delete the cache to start again.`, because `it` names the report.
- The relation between the parts of a sentence that you split.
  A connective, such as "because" or "so", keeps it.
  No piece of the old sentence stays behind as a fragment.
- The thing that a sentence points to in another part of the document, such as `the steps above` or `the next section`.
  A rewrite that moves or splits the sentence keeps it where that thing still lies above or next.

Two changes look like fixes but change the meaning:

- A relative clause, such as `where two columns share their type`, narrows a noun.
  It is not a condition, so it stays after its noun.
- A sentence that states one relation between several things states one fact.
  Do not split it.

## The form

The tersely defaults for documents:
- Full sentences, each with a verb and a stop at its end.
  A stop after a phrase does not make a sentence.
- A heading names a section, so it can be a phrase without a stop.
  A cell of a table can be a phrase too.
- Write a phrase as the full sentence that it means, and add no claim.
  For example, `Support for Windows and macOS.` under the heading of a tool becomes `The tool supports Windows and macOS.`.
- A list after a sentence that ends with a colon continues that sentence, so its items can be phrases without a stop.
  All items of one list end in the same way.
- An item that names a subject can hold a nested list with the full sentences about that subject.
- One fact per sentence, the condition before the statement, at most 25 words per sentence, and no two sentences on one line.
- Active voice where the document names the actor and the actor matters.
  A passive is correct if the document does not name the actor, or if the actor does not matter.
  It is correct too if the object matters more than the actor.
  Do not search the code for the actor, because a document that names what only the code shows ties itself to the code.
- Allowed modal verbs only (`can`, `will`, `must`).
- American spelling, no contractions, no semicolons, no em dashes, no idiomatic phrasal verbs.
  The check knows only a list of British spellings and phrasal verbs, so read for the others too.
- English in ASCII.
  Backticks can hold a character outside ASCII.
- A name of code, a command, a path and a flag go in backticks.
- Keep the code, the targets of links and images, the HTML, the front matter and the hard line breaks as they are.
  The text of a link is prose, so it can change, but its target stays.
- The text of a heading changes only to fix an error, because a link can point to its anchor.
  If a link points to its anchor, or to the anchor of another heading that the change moves, the heading stays as it is.
  Its error goes to the user, who decides whether to change the heading with each link to its anchor, or to keep the heading.
  The question names the links that a search of the repository finds.
  It also says that a search finds no link from outside the repository, such as one in a release note.
  A heading that the user keeps takes an `ignore` directive, whose reason says that the user keeps the heading for its links.
  Put that directive right after the last word of the heading, with no space before it.
  A space stays in the text of the heading, and a renderer can make the anchor from that text.
- In Markdown, put a new directive after the text of its line, as `ignore`.
  An example is `You should restart. <!-- tersely: ignore[Modals] the line quotes a style guide -->`.
  A directive on a line of its own splits a paragraph, a list or a quote.
  On a line that ends with a hard line break, put the directive before the two spaces or the backslash.
- A directive suppresses each finding of its rules on its line.
  So before you add one, fix each true finding of the rules that it names on that line.
  If a true finding of a rule stays there because its fix needs a fact, name no directive for that rule on that line.
  Then a wrong finding of that rule on that line stays too, until the fact comes.
- Join or break a line with a directive by hand only if each finding that the directive hides stays on its line.
  No other finding of its rules can come to that line either.
