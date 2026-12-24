# Stage 1: Decide the deletions

Each agent that edits works in a worktree of its own, so agents can edit the parts of one file in parallel.

Stage the files of the scope with `git add <file>...`, and create a snapshot of the tracked working tree as the base:

```sh
base=$(git stash create)
```

`git stash create` writes that snapshot as a commit, and it changes neither the index nor the files.
If it prints nothing, neither the index nor the tracked files differ from `HEAD`, so use `HEAD` as the base.

- Outside Orca, create each worktree with `git worktree add --detach <folder outside the repository>/<part> "$base"`.
- In Orca, `worker-start` creates the worktree of each worker.
  Pass `--worktree new-child --base-branch "$base" --setup skip`.
  In the worker's prompt, write `Worktree: the folder where you start` and list each file path relative to the repository root.
  Read the created worktree path from the receipt, and read its branch name with `git -C <worktree> branch --show-current` before removing it.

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

In an inline comment, delete each sentence that says what the code does or how it does it, and retain the why.
The why is what the code cannot say: a reason, a constraint, a warning, or an outside fact.

- A sentence that appears to describe how can contain a why.
  Extract the why from such a sentence, and rewrite it.
- A cost, such as a complexity, a count of allocations or a size in bytes, is a why if it explains a choice.
  For example, `Each term costs a few comparisons.` explains why a short sum merges in place.
  Retain its unit and its scope.
- Delete a history of the code, unless it explains why the code is as it is.
  The history can be of the change that the commit contains, such as `// Now uses a map.`.
  It can also be of earlier versions, such as `// This was a list before 0.3.`.
  However, retain a rejected alternative and its reason, the measurement behind a choice, and an attempt that failed.
  They prevent the next reader from returning to the obvious approach.
  A measurement retains its conditions or its source.
- The reader of a doc comment is a caller who does not read the code, so what the item does is its content.
  A doc comment first says what its item is or what it does.
  Delete a doc comment that only repeats the signature of its item, such as its name, parameters, return type, public fields, or enclosing type.
  Retain a doc comment that adds a fact the signature omits, such as a unit, precondition, boundary case, side effect, error condition, or type.
  Retain a tag that a type checker or a linter reads, such as a typed `@param` of LuaCATS, JSDoc or PHPDoc.
  If the project enables a documentation lint, such as `missing_docs` or `exported`, retain each doc comment or tag that the lint requires.
  If any prose sentence or section of a doc comment stays, its first sentence stays too.
- A test whose name says which case it checks needs no doc comment.
  Otherwise, its doc comment says only what the name cannot say, such as why the test uses its input.
- Read a phrase, such as `A small instance for testing.`, as the full sentence that it means.
  If that sentence says only what the code says, such as the name or the type of its item, delete the phrase.
  Otherwise retain it for its claim.
  A heading of Markdown and a cell of a table are not such phrases, so this rule does not apply to them.
- A module or file doc comment is a doc comment, not a plain file header.
  Examples are `//!` in Rust, a module docstring in Python, `// Package ...` in Go, and `/** @file */` in Doxygen.
  Its sentences follow the rules of a doc comment above.
- A plain file header comment stays only for the usage of a script, the source of ported code, or a caution for the file.
- A license or copyright notice stays as it is.
  Any line that a tool reads, such as a directive, an encoding line or a `@generated` marker, stays as it is too.
- After each deletion, read the comment block that remains from its first line, as a reader who never saw the deleted text.
  If the first sentence is deleted, the next sentence becomes the first one, and no sentence before it introduces its subject.
  A remaining sentence breaks if one of these is true:
  - A word depends on other text for its meaning, and the reader cannot find that subject, set, contrast or step without doubt.
    The word also breaks if it now points to another subject than before.
    For example, the deletion of the middle sentence of `The backup cache is small. The primary cache holds live entries. It is capped.` moves the cap to the backup cache.
    The reader looks in the remaining block and in the code that the block describes.
    For a doc comment, that code is the name and the signature of its item.
    For an inline comment, it is the code that the comment describes.
    Such words are pronouns (`it`, `they`), possessives (`its`, `their`) and `the` with a noun (`the rows`, `the other end`).
    `This`, `that`, `these`, `those` and `such` are such words when they precede a noun or occur alone.
    `Then`, `so`, `otherwise`, `instead`, `also`, `too`, `above` and `below` are such words only when their condition, reason or counterpart is outside their own sentence.
  - The sentence is false without the deleted text.
  - The sentence was the reason or the premise of the deleted text, and the reader no longer finds what it is the reason for.
    For example, the deletion of `The flag changes only after the transfer.` from `The flag changes only after the transfer. The writes route by the flag.` leaves a reason without its conclusion.
  - The sentence now describes other code, such as the declaration below instead of the code that the deleted text named.
  - The sentence stays in a doc comment whose first sentence is deleted.
  A deletion is allowed only if each remaining sentence is still correct after it, with the allowed rewrites.
  Otherwise, the deleted text stays.
- If the decision is unclear, retain the comment, because a deleted warning costs more than a redundant line.

<!-- tersely-off[table]: each row pairs a phrase with the text that replaces it. -->
| Old text | New text |
|---|---|
| `// Loop over the rows and add up the widths.` | (deleted) |
| `// The rows of the table.` before `std::vector<Row> rows;` | (deleted) |
| `// Copy the buffer before the call, because the callback can free it.` | `// The callback can free the buffer.` |
| `// Retry up to 3 times. The server drops the first request after a restart.` | `// The server drops the first request after a restart.` |
| `// The server closes an idle connection after 30 s.` | (stays) |
| `"""Return the name."""` under `def _name(self) -> str:` | (deleted) |
| `` /// Returns the byte offset of the first non-blank character from `at`. `` before `size_t skip_blanks(std::string_view text, size_t at)` | (stays) |
| `// Ends that are not integers.` `// The functions that take such ends match exactly.` | (is not deleted as it is, because `such ends` refers to the first sentence) |

<!-- tersely-on -->
