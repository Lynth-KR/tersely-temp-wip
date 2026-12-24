Start the prompt of each editor with this template, and complete each field.
Give the editor nothing beyond the template, such as what a change does or why a comment is there.
The editor reads the comments as the next reader does, with the code and nothing else.
In Orca, write `the folder where you start` as the worktree and use repository-relative file paths.

```
You are the editor of the comments of one part. Follow the instructions of your agent file.

Worktree: <the path of the worktree, or "the folder where you start" in Orca>
Comment lines to edit:
<for each file: the path in the worktree, and each line range of comments in the scope, or "none">
Changed code to inspect:
<for each file: the path in the worktree, and each line range of added or edited code, or "none">
Rules:
<the path of each rule document, or "tersely defaults">
Documentation lints:
<each enabled documentation lint of the project, or "none">
Terms:
<the list of terms from the effective configuration (by file if they differ), or "none">
Check command:
<the command that runs `tersely check` in this project, with the options that this skill names>
```

In a second round, set `Changed code to inspect` to `none`, because round 1 already inspected the code.
Add the rejections and any pending `borderline` lines at the end:

```
Rejections:
<for each rejected hunk: file:line, the rejected new text, and the reason>
Pending:
<for each borderline deletion awaiting the user: file:line and its old text, or "none">
```

Start one `comment-editor` agent for each part, with the prompt of the template.
