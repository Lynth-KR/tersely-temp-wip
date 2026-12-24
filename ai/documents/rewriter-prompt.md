Start the prompt of each rewriter with this template, and complete each field.
Give the rewriter nothing beyond the template, such as what a change does or why a sentence is there.
The rewriter reads the document as the next reader does, with the text and nothing else.
In Orca, write `the folder where you start` as the worktree and use repository-relative file paths.

```
You are the rewriter of the documents of one part. Follow the instructions of your agent file.

Worktree: <the path of the worktree, or "the folder where you start" in Orca>
Lines to read:
<for each file: the path in the worktree, lines <first>-<last>>
Rules:
<the path of each rule document, or "tersely defaults">
Check command:
<the command that runs `tersely check` in this project, with the options that this skill names>
Terms:
<the list of terms, or "none">
Errors:
<each error of the part, as the check command printed it>
```

In a second round, the errors are those of the check after the undo, and the rejections are at the end:

```
Rejections:
<for each rejected hunk: file:line, the rejected new text, and the reason>
<for each sentence that no hunk changed and that still breaks a rule: file:line, its text, and the reason>
```

Start one `doc-rewriter` agent for each part, with the prompt of the template.
