# Stage 1: Check the claims

Skip this stage if the user did not choose a `doc-checker`, and write that to `claims.txt` in the folder of the run.

1. Start one `doc-checker` agent for each region, all at once.
   It changes nothing, so it needs no worktree.
   Start the prompt of each checker with this template:

   ```
   You are the checker of the claims of one region. Follow the instructions of your agent file.

   Lines to read:
   <for each file: the path, lines <first>-<last>>
   ```

   Give a checker nothing beyond the template.
2. For each claim that a checker reports, read the code that it names.
   For a missing name, run the same searches with the same paths, and check that they cover each place where the project defines its names.
   Retain only the reports that the code confirms, because an agent that only reports can invent a problem.
3. Write each report to `claims.txt`, with your verdict: confirmed, or not confirmed and why.
   If no checker reports a claim, record that in `claims.txt`.
4. Ask the user how to fix each confirmed claim.
   The content belongs to the author, and the wrong side can be the code.
5. Write the fix that the user provides, and leave the other claims as they are.
   Note each fix in `claims.txt`.

The artifact is `claims.txt`, with the answer of the user for each confirmed claim.
