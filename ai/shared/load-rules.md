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
