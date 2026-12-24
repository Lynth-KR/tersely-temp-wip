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
     If step 3 is not in your context, read `.claude/skills/tersely-audit/stage1.md` again.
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

## The meaning checklist

A rewrite retains the meaning of the old text.
Each of these things stays as it was:

- A condition, a purpose and a cause.
  "So that" states a purpose, and "so" states a result.
  The cause and the effect are not swapped.
- A hypothesis.
  If a `would` states a hypothesis, state its condition with "If" or "Without" when the text or the code specifies it.
  Otherwise retain the `would` and the hypothesis as they are.
  A `would` of a past habit stays.
  A quotation stays word for word.
  In indirect speech, the `would` stays, and so does the speaker, if the text names one.
  Do not turn a hypothesis into a fact or into a possibility.
- The strength of each claim.
  A possibility stays a possibility, a requirement stays a requirement, and a fact stays a fact.
  A word of frequency or likelihood, such as `usually`, `rarely` or `probably`, stays.
  A `should` about what a person or a caller does states a requirement or advice.
  A `should` about the state of the program states an expectation.
  A `should` becomes `must` only if it states a requirement.
  If it states an expectation, such as `This should never happen`, state the reason or the condition that makes it true.
  If it states advice, state the fact behind the advice.
  Do not turn an expectation or advice into a bare fact or a requirement.
- Each word of quantity, such as "every", "each", "all" and "only", and each negation.
- The actor of each action.
  A new subject, such as the subject of a passive that becomes active, names the actor that the old text or the code specifies.
  Check each new subject against that place, and do not name an actor that neither specifies.
- The thing that each pronoun, possessive and `the` with a noun points to.
  `This`, `that`, `these`, `those` and `such` point to a thing too, when they precede a noun or occur alone.
  A split, a new subject or a moved clause can point the word to another thing.
  You can write the name of the thing in place of the word, such as `the result of insertAll`.
  For example, after `insertAll stops at the first key that repeats.`, the sentence `Its result is ignored here.` does not become `This constructor ignores its result.`, because `its` can name the constructor.
- The relation between the parts of a sentence that you split.
  A connective, such as "because" or "so", retains it.
  No piece of the old sentence remains as a fragment.

Two changes look like fixes but change the meaning:

- A relative clause, such as `where two columns share their type`, narrows a noun.
  It is not a condition, so it remains after its noun.
- A sentence that states one relation between several things states one fact.
  Do not split it.
