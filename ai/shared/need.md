In an inline comment, delete each sentence that says what the code does or how it does it, and keep the why.
The why is what the code cannot say: a reason, a constraint, a warning, or an outside fact.

- A sentence that reads as how can hold a why.
  Take the why out of such a sentence, and write it again.
- A cost, such as a complexity, a count of allocations or a size in bytes, is a why if it explains a choice.
  For example, `Each term costs a few comparisons.` explains why a short sum merges in place.
  Keep its unit and its scope.
- Delete a history of the code, unless it explains why the code is as it is.
  The history can be of the change that you commit now, such as `// Now uses a map.`.
  It can also be of earlier versions, such as `// This was a list before 0.3.`.
  However, keep a rejected alternative and its reason, the measurement behind a choice, and an attempt that failed.
  They stop the next reader from a return to the obvious way.
  A measurement keeps its conditions or its source.
- The reader of a doc comment is a caller who does not read the code, so what the item does is its content.
  A doc comment first says what its item is or what it does.
  Delete a doc comment whose item says enough with its name and its signature.
- A test whose name says which case it checks needs no doc comment.
  Otherwise, its doc comment says only what the name cannot say, such as why the test takes its input.
- Read a phrase, such as `A small instance for testing.`, as the full sentence that it means.
  If that sentence says only what the code says, such as the name or the type of its item, delete the phrase.
  Otherwise keep it for its claim.
  A heading of Markdown and a cell of a table are no such phrases, so this rule does not apply to them.
- A file header comment stays only for the usage of a script, the source of ported code, or a caution for the file.
- After each deletion, read the comment block that remains from its first line, as a reader who never saw the deleted text.
  If the first sentence goes, the next sentence becomes the first one, and no sentence before it introduces its subject.
  A remaining sentence breaks if one of these holds:
  - A word takes its meaning from other text, and the reader cannot find that subject, set, contrast or step without doubt.
    The word also breaks if it now points to another subject than before.
    For example, the deletion of the middle sentence of `The backup cache is small. The primary cache holds live entries. It is capped.` moves the cap to the backup cache.
    The reader looks in the remaining block and in the code that the block describes.
    For a doc comment, that code is the name and the signature of its item.
    For an inline comment, it is the code that the comment describes.
    Such words are pronouns (`it`, `they`), possessives (`its`, `their`) and `the` with a noun (`the rows`, `the other end`).
    `This`, `that`, `these`, `those` and `such` are such words when they stand before a noun or alone.
    `Then`, `so`, `otherwise`, `instead`, `also`, `too`, `above` and `below` are such words only when their condition, reason or counterpart is outside their own sentence.
  - The sentence is false without the deleted text.
  - The sentence was the reason or the premise of the deleted text, and the reader no longer finds what it is the reason for.
    For example, the deletion of `The flag changes only after the transfer.` from `The flag changes only after the transfer. The writes route by the flag.` leaves a reason without its conclusion.
  - The sentence now describes other code, such as the declaration below instead of the code that the deleted text named.
  A deletion goes only if each remaining sentence holds after it, with the changes that the instructions above allow you.
  Otherwise, the deleted text stays.
- If the decision is unclear, keep the comment, because a deleted warning costs more than a redundant line.

| Old text | New text |
|---|---|
| `// Loop over the rows and add up the widths.` | (deleted) |
| `// The rows of the table.` before `std::vector<Row> rows;` | (deleted) |
| `// Copy the buffer before the call, because the callback can free it.` | `// The callback can free the buffer.` |
| `// Retry up to 3 times. The server drops the first request after a restart.` | `// The server drops the first request after a restart.` |
| `// The server closes an idle connection after 30 s.` | (stays) |
| `// Ends that are not integers.` `// The functions that take such ends match exactly.` | (does not go as it is, because `such ends` points to the first sentence) |
