---
name: "tersely-doc-audit"
description: "When a request asks you to check, audit or polish existing Markdown documents, use this skill. It polishes about 1,000 lines of prose in one run, together with the user, and retains the content of the author and the structure of each document. If the user agrees, a checker agent first reports each claim that the code contradicts, and the user decides each fix. Then a manager for each region has rewriters fix the form by the rules, and you reduce the errors to zero. To polish the Markdown of a change before its commit, use tersely-doc-review. For the comments of code, use tersely-audit."
---

# tersely-doc-audit: polish existing Markdown documents with the user

A request names Markdown documents or folders, and asks you to check or polish them.
The audit polishes the form, and the content, the order and the scope of each document stay as the author wrote them.
To polish the Markdown of a change before its commit, use the `tersely-doc-review` skill.

Tersely requires Markdown documents to follow these principles.
The rules, the checks and the steps below serve them.

1. The author decides what a document says, because the author wrote it for a purpose that a polish does not know.
   A polish changes the form, and it leaves the content, the scope and the order of the sections and blocks to the author.
   A gap, a poor order or a claim that the code contradicts is reported to the user, and no agent fills or moves it alone.
2. Each sentence makes a claim, so it is a full sentence with a verb.
   A phrase or a label makes no claim, and a stop after a phrase does not make a sentence.
   A heading names a section, and a cell of a data table contains data, so they can be phrases.
3. The text allows only one reading, because a reader who must guess a condition or a strength can misuse what the document describes.
   A rewrite replaces each word, modal or hedge that allows two readings, and a claim states its condition.
   A rewrite never presents a guess as a fact to remove a modal or a hedge.
4. Every document uses one form, because no rule and no review reads a text that a layout hides.
   Prose is full sentences or the items of a list, never a table.
   Code goes in a fence or in backticks.
   A table stays only if its rows and columns contain data, between `tersely-off[table]` with a reason and `tersely-on`.
   A directive states why its text must stay outside a rule, and it never hides an error that a rewrite can fix.
5. A rewrite retains each claim and invents none, because a reader treats each sentence of a document as a fact.
   It uses no more words than its claims need.
   It retains the structure of the document: its blocks, its code, the targets of its links, its HTML and its hard line breaks.
   It adds structure only in two ways.
   It puts backticks around a name of code, a command, a path or a flag, and it adds a directive for a wrong finding.
   The truth outranks the form: no agent invents a fact or drops a claim to satisfy a rule.
   If a rule asks for a guess or for the loss of a claim, the agent leaves the text.
   A judge or the user decides.
6. A passing check proves only the form that the linter reads, because the linter cannot judge truth or meaning.
   A judge reads the final text of the whole scope, and not only the diff.
   It approves only a text that follows each principle, also where the change left an old fault in place.
7. The user is accountable for the documents.
   A new fact comes from the user, or in a review from the change that the commit contains.
   The fix of each claim that the code contradicts comes from the user.
   The user also decides whether each table stays as data or becomes a list or sentences.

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
Of these documents, use the rules for prose and for Markdown, and not the rules only for comments.
The artifact is the list of the rule documents that you use, or a line that says that you use the defaults.

Run each check that you read with `--format grouped`.
That format prints the path of each file once.
A message that repeats within one file appears once, as a note at the end of that file, such as `[1]`.
If the check command does not know the format, use the default format.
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

At the first run of this skill in a session, ask the user which model and which effort each kind of agent uses.
Ask before the first agent starts.
Name each kind and its job, and recommend a model for each, unless this skill says to recommend none.
In Antigravity alone, list the models that `invoke_subagent` accepts in this session, including concrete model and effort options.
A model of another company, such as Claude or GPT, is a choice only in Orca.
Use the answer for each later run in the session.
Do not choose a model yourself or save the answer as a preference.
If a report asks for the models of a run, record the models that the agents used.
This skill has three kinds of agent:

- `doc-checker` checks the claims of one region against the code.
  In Orca, the choices are Opus 5.5 (high), Sonnet 5.5 (high or medium) and Gemini 4 Hydrogen (high).
  In Antigravity alone, present the high-capability model and effort options from `invoke_subagent`.
  Recommend a stronger model for code that is hard to read.
- `doc-manager` judges the rewrites of one region in place of you, so it runs on your model and your effort.
  Do not ask about it, and use another model only if the user asks for one.
  Pass `Model: "inherit"` in Antigravity alone.
- `doc-rewriter` rewrites the prose of one part by the rules.
  In Orca, the choices are Gemini 4 Hydrogen (low) and Haiku 5.5 (medium), and recommend neither because no measurement favors one.
  In Antigravity alone, present the lighter model and effort options from `invoke_subagent`, and recommend none.

Find the runtime of the session before you start an agent.
The session runs in Orca if it has the environment variable `ORCA_CLI_COMMAND` or `ORCA_TERMINAL_HANDLE`.
Otherwise it runs in Antigravity alone.

In Orca, follow the `orchestration` skill of Orca, and start each agent as a worker:

- Below, `<orca>` is the Orca CLI executable that the `orchestration` skill of Orca resolves.
- Pass `--agent` with the Orca agent id that runs the chosen model (such as `claude`), and pass `--effort` only with `--model`.
- Begin the spec with `Read .agents/agents/<agent>.md and follow it.`, and then include the prompt.
- A worker sends its report with `worker_done`.
  When an agent file asks to report only `DONE`, the body of `worker_done` is `DONE`.

In Antigravity alone, start each agent as a subagent with `invoke_subagent`:

- Pass `TypeName: "self"`, `Workspace: "inherit"`, a distinct `Role`, and the `Model` that the user chose (or `"inherit"` when the agent uses your own model).
- Begin `Prompt` with `Read .agents/agents/<agent>.md and follow it.`, and then give the prompt.
- Start independent agents in parallel in one turn, then end your turn without polling and wait for their completion messages.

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

1. For Stage 1 (check the claims), read `.agents/skills/tersely-doc-audit/stage1.md` and follow it.
2. For Stage 2 (rewrite the prose), read `.agents/skills/tersely-doc-audit/stage2.md` and follow it.
3. For Stage 3 (reduce the errors to zero), read `.agents/skills/tersely-doc-audit/stage3.md` and follow it.

## The form

The tersely defaults for documents:
- Full sentences, each with a verb and a stop at its end.
  A stop after a phrase does not make a sentence.
- A heading names a section, so it can be a phrase without a stop.
- Write a phrase as the full sentence that it means, and add no claim.
  For example, `Support for Windows and macOS.` under the heading of a tool becomes `The tool supports Windows and macOS.`.
- A list after a sentence that ends with a colon continues that sentence, so its items can be phrases without a stop.
  All items of one list end in the same way.
- An item that names a subject can contain a nested list with the full sentences about that subject.
- Never place prose in a table, because `table` reports every Markdown or HTML table and no rule of prose reads its cells.
  Rewrite a table of prose, such as descriptions or reasons, as a list or full sentences.
  An item can name its subject, and a nested list below it contains the full sentences about that subject.
  Retain a table only if its rows and columns contain data, such as numeric measurements or program output, and not prose.
  A cell of a data table can be a phrase.
  Place such a table between `<!-- tersely-off[table]: <reason> -->` and `<!-- tersely-on -->`, each on a line of its own.
  Change no text inside any table, including a table between `tersely-off[table]` and `tersely-on`, except a table change that the user approves.
  A rewriter leaves every table untouched because `--same-structure` does not compare cell text and changing a table alters document structure.
  The main agent proposes the fix and applies it only after the user approves.
- One fact per sentence, the condition before the statement, at most 25 words per sentence, and no two sentences on one line.
- Active voice where the document names the actor and the actor matters.
  A passive is correct if the document does not name the actor, or if the actor does not matter.
  It is correct too if the object matters more than the actor.
  Do not search the code for the actor, because a document that names what only the code shows becomes dependent on the code.
- Allowed modal verbs only (`can`, `will`, `must`).
- American spelling, no contractions, no semicolons, no em dashes, no idiomatic phrasal verbs.
  The check recognizes only a list of British spellings and phrasal verbs, so look for the others too.
- Use a short verb of Old English origin, such as `give`, `take`, `hold`, `keep`, `make`, `get`, `go`, `put` or `let`, only in its literal sense.
  Where such a verb is figurative or allows two readings, use the Latinate verb with the exact meaning.
  Examples are `contain`, `produce`, `accept`, `retain`, `obtain`, `place` and `remove`.
  A plain style does not require these short verbs, because a precise Latinate verb is clearer in a technical text.
  For example, `This list holds the names.` becomes `This list contains the names.`.
- `is not X` denies a classification, and `is no X` stresses an absence, so a classification uses `is not X`.
- English in ASCII.
  Backticks can contain a character outside ASCII.
- A name of code, a command, a path and a flag go in backticks.
- Each noun states which thing it names.
  A generic noun, such as `opener`, `closer` or `marker`, adds its thing, as in `comment opener`, `list marker` or `the opener of a level`.
  Add the thing only if the document specifies it.
- Retain the code, the targets of links and images, the HTML, the front matter and the hard line breaks as they are.
  The text of a link is prose, so it can change, but its target stays.
- The text of a heading changes only to fix an error, because a link can point to its anchor.
  If a link points to its anchor, or to the anchor of another heading that the change moves, the heading stays as it is.
  Its error is reported to the user, who decides whether to change the heading with each link to its anchor, or to retain the heading.
  The question names the links that a search of the repository finds.
  It also says that a search finds no link from outside the repository, such as one in a release note.
  A heading that the user retains receives a `tersely-ignore` directive, whose reason states that the user retains the heading for its links.
  Put that directive right after the last word of the heading, with no space before it.
  A space remains in the text of the heading, and a renderer can derive the anchor from that text.
- In Markdown, place a directive for one line as `tersely-ignore` after the text of its line.
  Every Tersely directive except `tersely-on` needs a rule list, a colon, and a reason of at least three words after the colon.
  `tersely-on` accepts no rule list and no reason.
  An example is `You should restart. <!-- tersely-ignore[modals]: the line quotes a style guide. -->`.
  A directive on a line of its own splits a paragraph, a list or a block quote.
  On a line that ends with a hard line break, put the directive before the two spaces or the backslash.
- A directive suppresses each finding of its rules on its line.
  So before you add one, fix each true finding of the rules that it names on that line.
  If a true finding of a rule remains there because its fix needs a fact, name no directive for that rule on that line.
  Then a wrong finding of that rule on that line remains too, until the user provides the fact.
- Join or break a line with a directive by hand only if each finding that the directive hides remains on its line.
  No other finding of its rules can move to that line either.
