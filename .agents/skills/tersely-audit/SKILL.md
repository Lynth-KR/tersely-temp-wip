---
name: "tersely-audit"
description: "When a request asks you to check, audit or clean the comments of existing code, and the code stays as it is, use this skill. It audits about 1,000 lines of comments in one run, together with the user. Two deleter agents judge each region on their own. You judge each proposed deletion, and reject each one that loses a fact, is unclear, or breaks the rest. If the user delegates clear deletions, you apply them and ask about borderline deletions and contradictions. Otherwise, you ask about clear deletions too. Then a manager for each region has rewriters fix the form by the rules, and you reduce the errors to zero. Code whose choice is not obvious and whose reason no comment states receives the line of principle 7 for the user to resolve later with `tersely-find-rationale`. To review the comments of a change before its commit, use tersely-review."
---

# tersely-audit: audit the comments of existing code with the user

A request names files or folders, and asks you to check or clean their comments.
The code stays as it is.
To review the comments of a change before its commit, use the `tersely-review` skill.
To investigate and resolve `needs-rationale` lines after an audit, use the `tersely-find-rationale` skill.

Tersely requires comments to follow these principles.
The rules, the checks and the steps below serve them.

1. A comment says what its reader cannot learn from the code that the reader sees, because a redundant line becomes outdated and obscures the warnings.
   The reader of an inline comment sees the code, and the caller who reads a doc comment sees only the name and the signature.
   So an inline comment contains a reason, a constraint, a warning, or an outside fact.
   A rejected alternative, a measurement or a failed attempt stays too, because it prevents the next reader from repeating the obvious approach.
   If the decision is unclear, the comment stays, because a lost warning costs more than a redundant line.
2. Each sentence makes a claim that a reader can check against the code, so it is a full sentence with a verb.
   A phrase, a label or the cell of a table makes no claim, and a stop after a phrase does not make a sentence.
   A filler verb around a restatement of the code makes no claim either, so such a sentence is a candidate for a deletion.
3. The text allows only one reading, because a reader who must guess a condition or a strength can break the code.
   A rewrite replaces each word, modal or hedge that allows two readings, and a claim states its condition.
   A rewrite never presents a guess as a fact to remove a modal or a hedge.
4. Every comment uses one form, because no rule and no review reads a text that a layout hides.
   Prose is full sentences or the items of a list, never aligned columns.
   Code goes in a fence or after a prompt.
   A directive states why its text must stay outside a rule, and it never hides an error that a rewrite can fix.
5. A rewrite retains each claim and invents none, because a reader treats each comment as a fact about the code.
   It uses no more words than its claims need.
   The truth outranks the form: no agent invents a fact or drops a claim to satisfy a rule.
   If a rule asks for a guess or for the loss of a claim, the agent leaves the text.
   A judge or the user decides.
6. A passing check proves only the form that the linter reads, because the linter cannot judge need, truth or meaning.
   A judge reads the final text of the whole scope, and not only the diff.
   It approves only a text that follows each principle, also where the change left an old fault in place.
7. The user is accountable for the comments.
   A new fact that the code does not show comes from the user.
   In an audit, each deletion and each contradiction is reported to the user too.
   The line `THE IMPLEMENTATION BELOW IS NON-OBVIOUS AND NEEDS A COMMENT EXPLAINING THE RATIONALE.` marks code whose reason no comment states yet.
   No agent changes its words.
   An agent deletes it only when it writes the reason that the user provided in its place, or when the user tells it to.
   A line break between its words is not a change, so the line can wrap to fit the length of a line.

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
The artifact is the list of the rule documents that you use, or a line that says that you use the defaults.

Run each check that you read with `--format grouped`.
That format prints the path of each file once.
A message that repeats within one file appears once, as a note at the end of that file, such as `[1]`.
If the check command does not know the format, use the default format.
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

At the first run of this skill in a session, ask the user which model and which effort each kind of agent uses.
Ask before the first agent starts.
Name each kind and its job, and recommend a model for each, unless this skill says to recommend none.
In Antigravity alone, list the models that `invoke_subagent` accepts in this session, including concrete model and effort options.
A model of another company, such as Claude or GPT, is a choice only in Orca.
Use the answer for each later run in the session.
Do not choose a model yourself or save the answer as a preference.
If a report asks for the models of a run, record the models that the agents used.
This skill has three kinds of agent:

- `comment-deleter` decides which sentences to delete.
  In Orca, the choices are Opus 5.5 (high), Sonnet 5.5 (high or medium) and Gemini 4 Hydrogen (high).
  In Orca, recommend Opus 5.5 and Gemini 4 Hydrogen, because deleters of different companies make fewer mistakes for the same reason.
  In Antigravity alone, present the high-capability model and effort options from `invoke_subagent`, and run two independent subagents with the user's chosen models.
  Recommend a stronger model for code that is hard to read, such as template metaprogramming, low-level optimization or mixed business logic.
- `comment-manager` judges the rewrites of one region in place of you, so it runs on your model and your effort.
  Do not ask about it, and use another model only if the user asks for one.
  Pass `Model: "inherit"` in Antigravity alone.
- `comment-rewriter` rewrites the comments of one part by the rules.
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

1. For Stage 1 (decide the deletions), read `.agents/skills/tersely-audit/stage1.md` and follow it.
2. For Stage 2 (fix the blanks), run `tersely check --fix` on the files of the scope.
   A safe fix changes only blanks in comments, such as the blank after the marker of a comment.
3. For Stage 3 (rewrite the comments), read `.agents/skills/tersely-audit/stage3.md` and follow it.
4. For Stage 4 (reduce the errors to zero), read `.agents/skills/tersely-audit/stage4.md` and follow it.

## The form

The tersely defaults:
- Full sentences, each with a verb and a stop at its end, also after a colon and at the end of a line of code.
  A stop after a phrase does not make a sentence.
- The summary of a declaration, the first sentence of a doc comment and a file header are full sentences too.
  Only the summary of a function can omit its subject and start with its verb, such as `Returns the row of the key.`.
  The text of a tag, such as the description of a parameter, can be a noun phrase.
- A heading of Markdown names a section, so it can be a phrase without a stop, also inside a doc comment.
  An example is `# Examples` in a doc comment of Rust.
  A cell of a table can be a phrase too.
- Write a phrase as the full sentence that it means, and add no claim.
  For example, `// A small instance for testing.` becomes `// The tests use this small instance.`.
- A list after a sentence that ends with a colon continues that sentence, so its items can be phrases without a stop.
  All items of one list end in the same way.
- A list ends at a blank comment line, and without one the next line continues the last item.
- Never put prose in aligned columns, such as a table of names and their reasons, or in an indented list.
  In a plain comment, `aligned` reports such text, because no rule of prose reads it.
  In a doc comment, `table` reports a table for the same reason.
  Write a list without an indent instead.
  An item can name its subject, and a nested list below it contains the full sentences about that subject.
  For example:

  ```
  # These checks are off everywhere:
  # - `modernize-use-trailing-return-type`
  #   - It is only for style.
  #   - The code convention is Google style.
  ```

  Put code in a fence of three backticks, or after a `$ ` prompt for a command, because an indent marks no code.
  In a doc comment, its doc tool determines what is code, such as a block after `::` in a Python docstring.
  Retain a table only if its rows and columns are data, such as the output of a program, and not prose.
  Put it between `tersely-off[aligned]: <why the text must be a table>` and `tersely-on`.
  In a doc comment, the directive names `table` in place of `aligned`.
- One fact per sentence, condition before statement, at most 25 words per sentence, and no two sentences on one line.
- An exception of another linter, such as `// NOLINTNEXTLINE(check)`, has its reason on its own line or in a comment right above it.
  That comment is a plain comment on a line of its own, and not a doc comment or another directive.
  If the line of the exception is too long, move its reason to such a comment.
  The reason of a Tersely directive stays on the line of the directive.
  Every Tersely directive except `tersely-on` needs a rule list, a colon, and a reason of at least three words after the colon.
  `tersely-on` accepts no rule list and no reason.
- Active voice where the old text or the code names the actor and the actor matters.
  If neither names the actor, if the actor does not matter, or if the object matters more than the actor, a passive is correct.
- Allowed modal verbs only (`can`, `will`, `must`).
- American spelling, no contractions, no semicolons, no em dashes, no idiomatic phrasal verbs.
- Use a short verb of Old English origin, such as `give`, `take`, `hold`, `keep`, `make`, `get`, `go`, `put` or `let`, only in its literal sense.
  Where such a verb is figurative or allows two readings, use the Latinate verb with the exact meaning.
  Examples are `contain`, `produce`, `accept`, `retain`, `obtain`, `place` and `remove`.
  A plain style does not require these short verbs, because a precise Latinate verb is clearer in a technical text.
  For example, `This list holds the names.` becomes `This list contains the names.`.
- `is not X` denies a classification, and `is no X` stresses an absence, so a classification uses `is not X`.
- English in ASCII.
  Backticks can contain a character outside ASCII.
- A name of code goes in the mark that the doc format of the comment recommends for code.
  Examples are backticks in Markdown and `{@code ...}` in Javadoc.
  A plain comment uses backticks.
- Each noun tells the reader which thing it names.
  A generic noun, such as `opener`, `closer` or `marker`, adds its thing, as in `comment opener`, `list marker` or `the opener of a level`.
