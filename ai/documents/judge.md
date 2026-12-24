A rewriter replies only that it finished, and it provides no reasons.
Judge each change from its old text and its new text alone, because a reason from the author of a change argues for the change.
Ignore any explanation beyond the completion signal in the report.

1. Run `tersely check --same-structure <worktree>`, and read each place that it reports.
   The command lists each line where a Markdown file of the worktree differs from its base in more than prose.
   A change of the structure can be only one of these two:
   - Backticks around a name of code, a command, a path or a flag that the old text contains as plain text
   - A new `tersely-ignore` directive after the text of a line, for a wrong finding, with its rule and its reason

   Reject each hunk with another change of the structure, also if the hunk contains one of the two.
   Reject each hunk that changes a line outside the lines of the part too.
   Reject each hunk that changes a line of a table, including cell text.
   From the worktree root, run `tersely check --min-severity suggestion --suppressions-location <a path that does not exist>` on the files of the part in the default format.
   Compare with the same check on the base, and reject each hunk that introduces an error not present at that text on the base.
   If a hunk adds a directive or changes a line that a directive covers before or after, check that file from the worktree root.
   Run `tersely check --ignore-directives --min-severity suggestion --suppressions-location <a path that does not exist>` on that file.
   Each finding of a rule of the directive on a line that the directive covers is a finding that it hides.
   Reject the hunk unless every hidden finding is wrong, including any old finding that the directive hid before.
2. Read the diff of the worktree with `git -C <worktree> diff --word-diff`.
3. If a hunk changes the text of a heading, search the repository for links to its anchor, such as `#the-old-heading`.
   Reject the hunk if such a link exists.
   Check whether the edit changes the anchor of another heading.
   Reject the hunk if a link points to such an anchor.
   Retain the error of such a heading for the question to the user, as the defaults below say.
4. Approve a hunk only if each of these is true:
   - Each claim of the old text stays in the new text, and the new text adds no claim.
   - The new text retains the meaning of the old text, as the checklist below says.
   - Each sentence of the new text has the form of the rules, or of the defaults below where the rules say nothing.
     A stop after a phrase does not make a sentence.
   - The new text allows only one reading, and no sentence of it contradicts another.
   - The new text adds no name that the list of terms replaces, unless the name means another thing there.
   - The new text follows each principle above, also where this list names no way to break it.
     A passing check is no reason to approve.
5. Write a verdict for each hunk: `file:line approve`, or `file:line reject: <reason>`.
   These verdicts are the record of the review, so do not skip one.
6. Undo each rejected hunk in the worktree.
   Then compare each block that contains an undone hunk with its old text, and undo each other hunk that now drops or repeats a claim.
   Change the verdict of each hunk that this reading undoes to a rejection, and repeat until each block retains its claims.
   If an approved change remains, apply it to your files with `git -C <worktree> diff --binary | git apply --3way`, and stage each changed file.
   If it reports a conflict, retain the approved text of each side, stage the file, and check it again.
   If the two cannot both stay, retain the text that you applied first, and report the other.
7. If 10 or fewer hunks fail, or at most a tenth of the hunks, fix their text yourself, and stage the file.
   `git apply --3way` of the next part fails on a file whose text differs from the index.
   Otherwise, remove the worktree, stage the files again, and create a new worktree as above.
   Refresh the base errors on the updated files of the part with `tersely check --min-severity suggestion --suppressions-location <a path that does not exist>` in the default format.
   Find the lines of the part again, because the approved hunks of item 6 can move them.
   Send the errors in those lines and the rejections to a new rewriter there.
   A part receives one new rewriter at most, so it runs at most 2 rounds.
   After the second round, fix the text yourself and stage the file, or retain the old text.
8. Remove the worktree.
   Outside Orca, run `git worktree remove --force <worktree>`.
   In Orca, end the worker as the `orchestration` skill of Orca says.
   Then remove its worktree with `<orca> worktree rm --worktree path:<worktree> --force` and delete its temporary branch with `git branch -D <branch>`.
