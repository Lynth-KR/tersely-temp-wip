An editor replies only that it finished, and it gives no reasons.
Judge each change from its old text and its new text alone, because a reason from the author of a change argues for the change.

1. Run `tersely check --comments-only <worktree>`, and reject each hunk that changes code.
   It names each line where the worktree differs from its base in more than comments.
   Reject each hunk that changes a line outside the part too.
2. Read the diff of the worktree with `git -C <worktree> diff --word-diff`.
3. Approve a hunk only if each of these holds:
   - The deleted text says only what the code does or how, or a history that does not explain why the code is as it is.
   - The new text keeps the meaning of the old text, as the checklist below says.
   - Each sentence of the new text has the form of the rules, or of the defaults below where the rules say nothing.
     A stop after a phrase does not make a sentence.
   - The new text reads in one way, and no sentence of it contradicts another.
   - The new text puts no prose in aligned columns, such as a table.
     A directive that keeps a table gives why the text must be a table, and the table holds data, not prose.
   - Each claim of the new text is true for the code.
   - After a deletion, no remaining sentence of the comment block breaks, as the item "After each deletion" in "Which comments stay" below says.
     Compare the whole old block with the whole new block in the worktree, also the lines that the hunk does not show.
   - The new text holds to each principle above, also where this list names no way to break it.
     A passing check is no reason to approve.
4. Write a verdict for each hunk: `file:line approve`, or `file:line reject: <reason>`.
   These verdicts are the record of the review, so do not skip one.
5. Undo each rejected hunk in the worktree.
   Then read again each block that an undone hunk touched, because the undone hunk can have held the repair of a deletion.
   If a deletion in that block now breaks a remaining sentence, undo it and each change that the editor made for it.
   Change the verdict of each undone hunk to a rejection.
   Repeat until each block holds.
   If an approved change remains, take it into your files with `git -C <worktree> diff --binary | git apply --3way`.
   If it reports a conflict, keep the approved text of each side, stage the file, and check it again.
   If the two cannot both stay, keep the text that you took first, and report the other.
6. If 10 or fewer hunks fail, or at most a tenth of the hunks, fix their comments yourself, and stage the file.
   `git apply --3way` of the next part fails on a file whose text differs from the index.
   Otherwise, remove the worktree, stage the files again, make a new worktree as above, and send the rejections to a new editor there.
   A part gets at most 2 rounds of rejections.
   After the second round, fix the comment yourself and stage the file, or keep the old text.
7. Remove the worktree.
   In Claude Code alone, run `git worktree remove --force <worktree>`.
   In Orca, end the worker as the `orchestration` skill of Orca says.
