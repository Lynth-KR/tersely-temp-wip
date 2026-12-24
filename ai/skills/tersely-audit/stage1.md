# Stage 1: Decide the deletions

{{include:worktrees}}

1. Give each deleter a worktree of its own, two for each region.
2. Start two `comment-deleter` agents for each region, all at once.
   If the user chose an agent for the truth, also start a third one with `Angle: need` for the first two, and `Angle: truth` for the third.
   Start the prompt of each deleter with this template:

   ```
   You are a deleter of the comments of one region. Follow the instructions of your agent file.

   Worktree: <the path of the worktree, or "the folder where you start" in Orca>
   Lines to read:
   <for each file: the path in the worktree, lines <first>-<last>>
   Rules:
   <the path of each rule document, or "tersely defaults">
   Documentation lints:
   <each enabled documentation lint of the project, or "none">
   Findings:
   <each finding of restates-code or code-like-comment in the region, or "none">
   ```

   If the user chose an agent for the truth, add its `Angle` line, as above, to the prompt of each agent.
   Give the agent for the truth the main worktree, because it only reads.
   Give a deleter nothing else.
3. For each region, run `tersely deletions <base> <worktree of the first deleter> <worktree of the second deleter>`.
   It prints each comment block that a deleter changed, with an ID, its old text, and the whole block that each deleter leaves.
   A `-` marks a line, so compare the sentences of the old block and of each new block.
   A line with `~` below a new block is a sentence of that block that the old block does not contain word for word.
   Case and punctuation count, and a run of spaces and line breaks counts as one space.
   A deleter only deletes, so that deleter cut or rewrote such a sentence, such as the rest of a sentence after a partial deletion.
   Check that each such sentence retains its claim.
   A word after `+` in the header of a new block is a word that the old block does not contain.
   If it lists a changed file whose comments Tersely does not read, run `git -C <worktree> diff --word-diff <base> -- <file>` in both worktrees.
   Then read each changed comment block whole, in the base and in both worktrees.
   Read each changed comment block with the code that it describes before you classify its deletions.
   If the deleters delete different parts of one sentence, the shared part counts as a deletion of both, and each other part as one.
   If both delete the same part of a sentence and write the rest with different words, choose one of the two.
   Classify each deletion by the rules of "Which comments stay" below, using the first case that applies:
   - If retaining the deleted text is clear, classify the deletion as `rejected`.
   - If the decision depends on a convention of the language or a preference of the project, classify the deletion as `borderline`.
     An example is a doc comment a language style guide expects on a public item when no rule document or project lint decides it.
     Uncertainty about whether the deleted text carries a fact is not `borderline`.
     Such a deletion falls to the last case below.
   - If both deleters propose the deletion and you agree, classify it as `clear`.
   - If only one deleter proposes the deletion and the visible code states every claim of the deleted text, classify it as `clear`.
     For a doc comment, the visible code is the name and the signature of its item.
   - Otherwise, the decision is unclear, so classify the deletion as `rejected`, as principle 1 says.
   For each comment block with a deletion, build the block that remains after the `clear` deletions, from the block in your files.
   Read that block from its first line, and judge it by the rules of "Which comments stay" below.
   If a `clear` deletion breaks only sentences that `borderline` deletions delete, join it with those deletions into one `borderline` item.
   Then read the block again.
   Otherwise, reclassify each `clear` deletion that breaks a remaining sentence as `rejected`, and read the block again.
   Judge each `borderline` item on the block that remains after that item and the `clear` deletions.
   If it breaks only sentences that other `borderline` deletions delete, join it with those deletions into one `borderline` item, and judge that item.
   Reclassify each `borderline` item that still breaks a remaining sentence as `rejected`.
4. Write each deletion from step 3 (`clear`, `borderline` and `rejected`) to `deletions.txt` in the folder of the run.
   For each block with a `clear` or `borderline` deletion, write the old text with each deletion marked and labeled with its class.
   Also write the whole block that step 3 built, even when a whole sentence is deleted, so each reader sees what remains.
   For a `borderline` item, the new text is the block that step 3 judged it on.
   Deletions that are possible only together form one item.
   For each `rejected` deletion, write its location and reason on one line.
   Name the sentence that breaks, the rule or fact that retains the text, or why the decision is unclear.
   Write each `WHY` item of the reports of both deleters to `rationale.txt` in the folder of the run, as the deleter wrote it.
   Two items with the same file, the same holder and the same first line are one item, with the lines of both.
   If they state different places among the copies of the line, such as `1 of 2`, or only one states a place, they remain two items.
   Do not judge or ask about them, because Stage 4 marks their code and the user can resolve them later with `tersely-find-rationale`.
   Then ask the user these items, if any:
   - Each `clear` item, with both texts of its block, unless the user delegated clear deletions to you
   - Each `borderline` item, with both texts of its block, your recommendation, and its reason
   - Each comment that the code contradicts, from the reports of the agents that checked the claims

   Do not ask the user about `rejected` deletions.
5. Record each user verdict, or the user's delegation of clear deletions, in `deletions.txt`.
   For each block, build the block that remains after the deletions to apply.
   If the user delegated clear deletions to you, apply the `clear` deletions and each `borderline` item that the user approves.
   Otherwise, apply only the deletions that the user approves.
   Judge the block by the rules of "Which comments stay" below.
   If a deletion breaks a remaining sentence, restore it, with each deletion of the same item.
   Judge the block again, until no sentence breaks.
   Write each restored deletion, its reason and the final block to `deletions.txt`, and tell the user.
   Write the new text of each block into your files.
   The index contains the base, so `git checkout -- <file>` restores the base of a file.
   Leave each comment that the code contradicts as it is, unless the user tells you what to do with it.
6. Remove the worktrees.
   Outside Orca, run `git worktree remove --force <worktree>`.
   In Orca, end each worker as the `orchestration` skill of Orca says.
   Then remove each created deleter worktree (not the main worktree of the truth agent) with `<orca> worktree rm --worktree path:<worktree> --force`.
   Delete each created temporary branch with `git branch -D <branch>`.

The artifacts are `deletions.txt` and `rationale.txt`.
Each `borderline` item has the verdict of the user.
Each `clear` deletion has the verdict of the user, or a line stating that the user delegated clear deletions to you.
Each `rejected` deletion has its reason line of step 4.

## Which comments stay

{{include:need}}
