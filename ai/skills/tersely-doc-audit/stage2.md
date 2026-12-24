# Stage 2: Rewrite the prose

1. Find the current lines of each region by its documents and the place of its sections among the headings.
   Run `<the check command of the run> --min-severity suggestion <path>...` on the scope in the default format.
   Retain the output for each region, because the prompt of each manager contains it.
   If the run has a format check, run it on the same files, and retain its output for each region too.
2. Stage the files of the scope and the configuration files that you changed with `git add <file>...`.
   Then create the base with `base=$(git stash create)`, so that the agents check with the same configuration as you.
   If it prints nothing, use `HEAD` as the base.
3. Create a folder for the output of each region in the folder of the run.
4. Start one `doc-manager` agent for each region, all at once, with your model and your effort, or with the model that the user asked for.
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
   Then find the lines of each region again by its documents and its sections, because a patch can move them.
   A patch can change the title of a heading, so find a section by its place among the headings too.
   Run the check command of the run on the files of each region.
   Each error in the lines of a region is one that its manager reports as remaining.
   Each hunk of its patches has a line in its `final.txt`.
   If not, return the region to its manager with what is missing.
6. Handle each item that a manager reports:
   - A hunk that still fails, or a sentence that still breaks a rule: fix the sentence yourself, or retain the old text.
   - A hunk whose meaning the manager cannot judge: judge it with the checklist below.
   - An error that needs a fact: record it for the question to the user.
   - A heading whose error stays because a link points to its anchor: record it for the user, as "The form" in `SKILL.md` says.
   - A `table` error: record it for the user, as "The form" in `SKILL.md` says.
7. Write the number of hunks that each manager approved and rejected to `stage2.txt` in the folder of the run.
   Add each item of step 6, with what you did about it.
   Then ask the user for each fact that an error needs, if any.
   Also ask the user about each heading with links to its anchor and each `table` error, if any.

The artifact is `stage2.txt`, the `final.txt` and the `verdicts.txt` of each region, and the answer of the user.

## The meaning checklist

{{include:documents/meaning}}
