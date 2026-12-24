# Fixes

`tersely check --fix` fixes the findings that a safe fix covers, and writes the files.

- `--unsafe-fixes` adds the unsafe fixes, and it needs `--fix` or `--fix-dry-run`.
- `--fix-dry-run` prints the changes of the fixes as a unified diff, changes no file, and exits 1 if there is a change.

With `--fix`, the findings that remain after the fixes are the output, and they set the exit status.
With standard input, `--fix` writes the fixed text to standard output and the findings to standard error.

## The fixes of each rule

A safe fix changes only blanks, so the meaning stays.
An unsafe fix changes words, letters or punctuation, or it deletes a comment without text.

- [`marker-space`](../rules/marker-space.md) has a safe fix.
  It writes a blank after the marker of a comment.
- [`comment-annotation`](../rules/comment-annotation.md) has a safe fix where it writes the blank after the colon.
  The fix is unsafe where it changes the capitals or writes the colon.
- [`empty-comment`](../rules/empty-comment.md) has an unsafe fix.
  It deletes the comment with its lines.
- [`terms`](../rules/terms.md) has an unsafe fix.
  It writes the term of the project in place of another name, with the case of the first letter of that name.
  It changes no name that a line break or markup splits.

A lower severity does not change the fixes, so `--fix` also fixes a `suggestion` that the output hides.

## What no fix changes

- No fix changes the line breaks or the first letter of a sentence, because only the author knows where each sentence starts and ends.
  So the author splits the sentences that share a line, breaks a line that is too long and joins a line that breaks too early.
- If a language has a built-in doc format, `--fix` changes no file of it until `[doc-formats]` names the format, or `"none"` (see [Doc comment formats](../formats/index.md)).
- `--fix` changes no reStructuredText file.

## How the fixes run

The fixes run in at most 10 rounds, until a round changes nothing.
A file retains its line endings.
