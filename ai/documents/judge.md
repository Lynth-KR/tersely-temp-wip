A rewriter replies only that it finished, and it gives no reasons.
Judge each change from its old text and its new text alone, because a reason from the author of a change argues for the change.

1. Run `tersely check --same-structure <worktree>`, and read each place that it reports.
   It names each line where a Markdown file of the worktree differs from its base in more than prose.
   A change of the structure can be only one of these two:
   - Backticks around a name of code, a command, a path or a flag that the old text holds as plain text
   - A new `ignore` directive after the text of a line, for a wrong finding, with its rule and its reason

   Reject each hunk with another change of the structure, also if the hunk holds one of the two.
   Reject each hunk that changes a line outside the lines of the part too.
   If a hunk adds a directive or changes a line that a directive covers before or after the hunk, run `tersely check --ignore-directives --min-severity suggestion <file>` in the worktree.
   Add `--suppressions-location <a path that does not exist>`, so the suppressions file hides nothing either.
   Each finding of a rule of the directive on a line that the directive covers is a finding that it hides.
   Reject the hunk unless each of them is wrong, also one that the old text hid.
2. Read the diff of the worktree with `git -C <worktree> diff --word-diff`.
3. If a hunk changes the text of a heading, search the repository for links to its anchor, such as `#the-old-heading`.
   Reject the hunk if such a link exists.
   Check whether the edit changes the anchor of another heading.
   Reject the hunk if a link points to such an anchor.
   Keep the error of such a heading for the question to the user, as the defaults below say.
4. Approve a hunk only if each of these holds:
   - Each claim of the old text stays in the new text, and the new text adds no claim.
   - The new text keeps the meaning of the old text, as the checklist below says.
   - Each sentence of the new text has the form of the rules, or of the defaults below where the rules say nothing.
     A stop after a phrase does not make a sentence.
   - The new text reads in one way, and no sentence of it contradicts another.
   - The new text adds no name that the list of terms replaces, unless the name means another thing there.
   - The new text holds to each principle above, also where this list names no way to break it.
     A passing check is no reason to approve.
5. Write a verdict for each hunk: `file:line approve`, or `file:line reject: <reason>`.
   These verdicts are the record of the review, so do not skip one.
6. Undo each rejected hunk in the worktree.
   If an approved change remains, take it into your files with `git -C <worktree> diff --binary | git apply --3way`.
   If it reports a conflict, keep the approved text of each side, stage the file, and check it again.
   If the two cannot both stay, keep the text that you took first, and report the other.
7. If 10 or fewer hunks fail, or at most a tenth of the hunks, fix their text yourself, and stage the file.
   `git apply --3way` of the next part fails on a file whose text differs from the index.
   Otherwise, remove the worktree, stage the files again, and make a new worktree as above.
   Run `tersely check --min-severity suggestion` on the files of the part in the default format, because an undo can bring back an error.
   Find the lines of the part again, because the hunks of step 6 can move them.
   Send the errors in those lines and the rejections to a new rewriter there.
   A part gets one new rewriter at most, so it gets at most 2 rounds.
   After the second round, fix the text yourself and stage the file, or keep the old text.
8. Remove the worktree.
   In Claude Code alone, run `git worktree remove --force <worktree>`.
   In Orca, end the worker as the `orchestration` skill of Orca says.
