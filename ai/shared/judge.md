An editor replies with `DONE` and any `WHY` items for changed code that lacks a rationale comment, and it provides no reasons for its edits.
Judge each edit from its old text and its new text alone, because a reason from the author of an edit argues for the edit.
Ignore any explanation of edits beyond `DONE` and the `WHY` items in the report.

1. Run `tersely check --comments-only <worktree>`, and reject each hunk that changes code.
   The command lists each line where the worktree differs from its base in more than comments.
   Reject each hunk that changes a comment outside the part or outside the scope too.
   From the worktree root, run `tersely check --min-severity suggestion --suppressions-location <a path that does not exist>` on the files of the part.
   Compare with the same check on the base, and reject each hunk that introduces an error not present at that text on the base.
   If a hunk adds a directive or changes a line that a directive covers before or after, check that file from the worktree root.
   Run `tersely check --ignore-directives --min-severity suggestion --suppressions-location <a path that does not exist>` on that file.
   Each finding of a rule of the directive on a line that the directive covers is a finding that it hides.
   Reject the hunk unless every hidden finding is wrong, including any old finding that the directive hid before.
2. Read the diff of the worktree with `git -C <worktree> diff --word-diff`.
   Read each changed comment block whole with the code that it describes.
3. First reject any hunk that drops a fact or why, removes text an enabled documentation lint requires, or breaks a remaining sentence or meaning.
   If whether a deleted line carries a fact is unclear, reject the hunk rather than classifying it as `borderline`.
   Otherwise, classify any deletion that depends on a language convention or a project preference as `borderline`.
   An example is a doc comment a language style guide expects on a public item when no rule document or project lint decides it.
   For each `borderline` deletion, record the old block and the proposed block after that deletion and any repair it needs.
   If the same hunk also has an unrelated form edit, record that edit as a rejection to apply yourself in item 6.
   Approve any other hunk only if each of these is true:
   - In an inline comment, the deleted text states only what the code does or how, or a history that does not explain why.
   - In a doc comment, the deleted text only repeats the signature, states a history that does not explain why, or documents a self-explanatory test.
     No enabled documentation lint requires the deleted text, as "Which comments stay" below says.
   - The new text retains the meaning of the old text, as the checklist below says.
   - Each sentence of the new text has the form of the rules, or of the defaults below where the rules say nothing.
     A stop after a phrase does not make a sentence.
   - The new text allows only one reading, and no sentence of it contradicts another.
   - The new text adds no name that the list of terms replaces, unless the name means another thing there.
   - The new text puts no prose in aligned columns, such as a table.
     A directive that retains a table states why the text must be a table, and the table contains data, not prose.
   - No line break of the new text leaves a last line of one to three words, unless the old text has the same line.
   - Each claim of the new text is true for the code.
   - After a deletion, no remaining sentence of the comment block breaks, as the item "After each deletion" in "Which comments stay" below says.
     Compare the whole old block with the whole new block in the worktree, also the lines that the hunk does not show.
   - The new text follows each principle above, also where this list names no way to break it.
     A passing check is no reason to approve.
4. Write a verdict for each hunk: `file:line approve`, `file:line borderline: <reason>`, or `file:line reject: <reason>`.
   These verdicts are the record of the review, so do not skip one.
5. Undo each rejected hunk and each `borderline` hunk in the worktree, together with any separate hunk that only repairs a `borderline` deletion.
   Then read again each block that an undone hunk touched, because the undone hunk can have contained the repair of a deletion.
   If a deletion in that block now breaks a remaining sentence, undo it and each change that the editor made for it.
   Change the verdict of each hunk that this reading undoes to a rejection, and retain each `borderline` verdict.
   Repeat until no block breaks.
   If an approved change remains, apply it to your files with `git -C <worktree> diff --binary | git apply --3way`, and stage each changed file.
   If it reports a conflict, retain the approved text of each side, stage the file, and check it again.
   If the two cannot both stay, retain the text that you applied first, and report the other.
6. Apply any unrelated form edit that you split from a `borderline` hunk, and stage the file.
   If 10 or fewer other hunks are rejected, or at most a tenth of the hunks, fix their comments yourself, and stage the file.
   `git apply --3way` of the next part fails on a file whose text differs from the index.
   Otherwise, remove the worktree, stage the files again, and create a new worktree as above.
   Refresh the base errors on the updated files of the part with `tersely check --min-severity suggestion --suppressions-location <a path that does not exist>` before the second round.
   Find the lines of the part and of each `borderline` block again, because the approved hunks of item 5 can move them.
   Send the rejections and any `borderline` blocks as `Pending` lines to a new editor there.
   A part receives one new editor at most, so it runs at most 2 rounds.
   After the second round, fix the comment yourself and stage the file, or retain the old text.
7. Remove the worktree.
   Outside Orca, run `git worktree remove --force <worktree>`.
   In Orca, end the worker as the `orchestration` skill of Orca says.
   Then remove its worktree with `<orca> worktree rm --worktree path:<worktree> --force` and delete its temporary branch with `git branch -D <branch>`.
