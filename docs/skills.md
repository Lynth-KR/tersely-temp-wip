# The skills

Each skill covers one case.
Other agents edit the comments or the prose, and the main agent or a manager judges each change.
Each skill and each agent reads [the principles](principles.md) before its steps, and a passing check is no reason to approve a change.
At its first run in a session, a skill asks you which model and which effort each of its agents uses.
In Orca, a skill starts its agents as Orca workers, and in Claude Code alone, as subagents.

- With `tersely-review`, an agent reviews the comments of a change right before its commit.
  The agent first fixes each comment that the change of the code makes false, because the editor does not know the change.
  Then each editor edits a part of the comments in a git worktree of its own, and it gives no reasons.
  An editor deletes what the code already says, and it keeps the why: a reason, a constraint, a warning, or an outside fact.
  The agent judges each hunk of the diff from its old text and its new text, and it takes the hunks that it approves.
  At the end, `tersely check` reports no error in the files of the commit.
- With `tersely-audit`, an agent audits the comments of the files that a request names, together with you, and the code stays as it is.
  One run covers about 1,000 lines of comments, in regions of about 400 lines, because you decide the deletions and the questions of one run.
  The skill refuses a larger run, and a request to finish the audit while you are away.
  It asks you only the items that need your decision, and it never commits.
  It writes the rest to `.tersely/audit/` in the repository, and `.tersely/.gitignore` keeps that folder out of git.
  - Before it changes a comment, it agrees with you on one name for each thing.
    It writes the other names to `[terms]` of the configuration.
    Then `Terms` reports an old name in the audit and in later commits.
  - First, two deleter agents judge each region on their own.
    A deleter reads a phrase as the full sentence that it means, and deletes it if that sentence only repeats the code.
    A deletion that breaks the rest of its comment goes only together with the broken sentence, and otherwise it stays.
    The agent reads each changed comment block whole, as `tersely deletions` prints it.
    A sentence that both delete goes if the agent agrees, and you agree or hand that agreement to the agent.
    A sentence that only one deletes goes only if its deletion breaks nothing and you approve it.
    The deleters report each comment that the code contradicts, and the audit leaves it for you to decide.
    They also report code whose choice is not obvious and whose reason no comment gives.
    Examples are two paths to one result and a constant that sets a limit.
    Each report names the simpler version that a maintainer can write, and what that version loses.
  - Then `tersely check --fix` fixes the layout.
  - Then a manager agent for each region, on the model of the main agent, splits the region into parts of about 100 lines.
    A rewriter agent fixes the errors of its part, and then each comment of the part that breaks the rules.
    It deletes no claim and adds none.
    The manager answers for the final text of its region: it reads each comment with its code, and it judges each hunk.
    It also runs the format check of the project, if it has one, because a linter does not read the indent of a comment line.
    It reports what only the agent or you can decide, such as a fact that the code does not show.
    A full sentence that a phrase becomes can only repeat the code, and then it goes if you agree.
  - At the end, the agent reads each comment of the scope again, as its last reader.
    It approves or fixes each comment that the code decides.
    It asks you only what the code cannot decide: a fact outside the code, the intent of the project, a deletion or a contradiction.
    It does not ask you to review the whole diff, and it names the command that shows the diff.
    The checks of the audit do not read the suppressions file, so the audit fixes the old errors of its scope too.
    `tersely check --comments-only` shows that only comments changed.
    `tersely check` reports no error in the scope.
    The tests of the project and the checks of its CI pass too, because code can read a comment by its text.
    A fixed line that you keep despite a failed check is the one exception, and the report names the failure.
  - Above each code that the deleters reported, the agent puts the fixed line `THE IMPLEMENTATION BELOW IS NON-OBVIOUS AND NEEDS A COMMENT EXPLAINING THE RATIONALE.`.
    It puts no line where a comment gives the reason.
    It also puts none where it finds no single copy of the code, or no place for the line that keeps the syntax.
    The report lists such code with the cause, the choice and its loss.
    `NeedsRationale` reports the line as a warning, so `tersely check --select NeedsRationale --min-severity warning` lists each line that remains, unless the configuration lowers the rule to `suggestion`.
    The line stays until you give the reason or tell an agent to delete it.
    After the run, the agent offers to find the reasons of the lines and of that code with you.
    It asks you for each one instead of guessing it.

- With `tersely-doc-review`, an agent polishes the Markdown of a change right before its commit.
  The author decides what a document says, so the skill changes the form and leaves the content, the order and the scope.
  If you agree, a checker agent first reports each claim that the code contradicts, and you decide each fix.
  Then each rewriter fixes the prose of a part in a git worktree of its own, and the agent judges each hunk.
  `tersely check --same-structure` shows that a rewrite kept the blocks, the code, the targets of links, the HTML and the hard line breaks.
  A rewrite adds structure only in two ways.
  It puts backticks around a name of code, a command, a path or a flag, and it adds a directive for a wrong finding.
  At the end, the agent reads the whole scope again, and `tersely check` reports no error in the Markdown files of the commit.
- With `tersely-doc-audit`, an agent polishes the Markdown documents that a request names, together with you.
  One run covers about 1,000 lines of prose in whole documents, in regions of about 400 lines.
  The skill refuses a larger run, and a request to finish the audit while you are away.
  It asks you only the items that need your decision, it writes its records to `.tersely/audit/`, and it never commits.
  - Before it changes a sentence, it agrees with you on one name for each thing, and it writes the other names to `[terms]`.
  - If you agree, a checker agent for each region reports each claim that the code contradicts.
    The agent keeps only the reports that the code confirms, and you decide each fix.
  - Then `tersely check --fix` fixes the layout.
  - Then a manager agent for each region has rewriters fix the prose, and it judges the final text of its region.
  - At the end, the agent reads each document again, and `tersely check` reports no error in the scope.
    `tersely check --same-structure` shows that only the prose changed.
    The exceptions are the fixes of claims that you gave, new backticks around names of code, and directives.
    The checks of the project for its documents pass too, such as a build of the site or a check of the links.

Each skill follows the rule documents that `AGENTS.md` or `CLAUDE.md` of the project imports with `@` or links to.
Without such a document, it uses the defaults of Tersely.
If the type of an agent is not available, the agent starts a general-purpose subagent that reads the agent file.
