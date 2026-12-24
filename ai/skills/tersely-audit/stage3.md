# Stage 3: Rewrite the comments

1. Find the current lines of each region, because the stages before can delete or move comments.
   Run `<the check command of the run> --min-severity suggestion <path>...` on the scope in the default format.
   Retain the output for each region, because the prompt of each manager contains it.
   If the run has a format check, run it on the same files, and retain its output for each region too.
2. Stage the files of the scope and the configuration files that you changed with `git add <file>...`.
   Then create the base with `base=$(git stash create)`, so that the agents check with the same configuration as you.
   If it prints nothing, use `HEAD` as the base.
   Record that base commit in `stage3.txt`, because Stage 4 diffs against it.
3. Create a folder for the output of each region in the folder of the run.
4. Start one `comment-manager` agent for each region, all at once, with your model and your effort, or with the model that the user asked for.
   Start the prompt of each manager with this template:

   ```
   You are the manager of the rewrite of one region. Follow the instructions of your agent file.

   Region:
   <for each file: the path, lines <first>-<last>>
   Base: <the commit of the base>
   Rules:
   <the path of each rule document, or "tersely defaults">
   Check command:
   <the check command of the run>
   Format check:
   <the format check, or "none">
   Format output on the base:
   <the output of the format check on the files of the region from step 1, or "none">
   Terms:
   <the list of terms, or "none">
   Errors:
   <the errors of the region from step 1>
   Rewriters: <the model and the effort that the user chose>
   Output folder: <the folder of step 3>
   ```

5. When each manager reports, apply its patches to your files, one by one, with `git apply --3way <patch>`.
   If one reports a conflict, retain the approved text of each side, stage the file, and check it again.
   If the two cannot both stay, retain the text that you applied first, and report the other.
   A part with no approved change has no patch.
   Then find the lines of each region again, because a patch can move them.
   Run the check command of the run on the files of each region.
   Each error in the lines of a region is one that its manager reports as remaining.
   Each hunk of its patches has a line in its `final.txt`.
   If not, return the region to its manager with what is missing.
6. Handle each item that a manager reports:
   - A hunk that still fails, or a comment that still breaks a rule: fix the comment yourself, or retain the old text.
   - A hunk whose meaning the manager cannot judge: judge it with the checklist below.
   - A comment that the code contradicts: record it for the question to the user.
   - An error that needs a fact: record it for the question to the user.
   - A candidate for a deletion: judge it by the rules of "Which comments stay" below, on the whole block after it.
     Classify each candidate as `clear`, `borderline` or `rejected` by the cases in step 3 of Stage 1, as one deleter.
     If step 3 is not in your context, read `{{target_dir}}/skills/tersely-audit/stage1.md` again.
     If the deletion breaks a remaining sentence, classify it as `rejected`.
7. Write the number of hunks that each manager approved and rejected to `stage3.txt` in the folder of the run.
   Add each item of step 6, with what you did about it, and a reason line for each `rejected` candidate.
   Then ask the user these items, if any:
   - Each comment that the code contradicts
   - Each fact that an error needs
   - Each `clear` candidate for a deletion, with both texts of its block, unless the user delegated clear deletions to you
   - Each `borderline` candidate for a deletion, with both texts of its block, your recommendation, and its reason

   Do not ask the user about `rejected` candidates.
8. If the user delegated clear deletions to you, apply the `clear` candidates and each `borderline` candidate that the user approves.
   Otherwise, apply only the candidates that the user approves.
   Build each block from its text in your files and these candidates.
   Judge it by the rules of "Which comments stay" below.
   If a deletion breaks a remaining sentence, restore it, and judge the block again, until no sentence breaks.
   Write each restored deletion, its reason and the final block to `stage3.txt`, and tell the user.
   Then write the block into your files.

The artifact is `stage3.txt`, the `final.txt` and the `verdicts.txt` of each region, and the answer of the user.

## Which comments stay

{{include:need}}

## The meaning checklist

{{include:meaning}}
