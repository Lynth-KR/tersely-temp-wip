<!-- `UPDATE_GENERATED=1 cargo test --lib rules::page` writes this page from the code of the rule. Do not edit it. -->

# `ambiguous-sentence-boundary`

A line that ends without a stop although the next word fits on it.

The default severity is `warning`.
The rule checks comments and documents.
The rule has no fix.

## What it reports

The rule reports a line that ends without a stop although the next word fits on it.
Here, a stop is `.`, `?` or `!`, because a sentence can continue after a colon.
The setting `line-length` determines the width of a line in a comment, and `document-line-length` determines it in a document.
Without `document-line-length`, the rule reports each line of a document without a stop, except the last line of a paragraph.

These line ends are no findings:

- The end of a line that contains only a tag that `paragraph-tags` names, such as `SAFETY:`
- A line of a paragraph without a stop at its end, because `sentence` reports that paragraph
- A hard line break of Markdown: two spaces, a backslash or `<br>` at the end of a line
- The end of a line in a line block of reStructuredText
- `\n` of Doxygen

## Why

Either the author omitted the stop of the sentence, or the sentence continues and its line break has no reason.
Only the author knows which of the two is true, so the rule has no fix.

## Examples

The rule reports this text:

```python
# Build the cache
# Load the rows from the file.
```

The rule does not report this text:

```python
# Build the cache.
# Load the rows from the file.
```

## Resolve a finding

- If the sentence ends on this line, end it with a stop.
- If the sentence continues, join the next line to it.

If the project breaks the lines of its documents at a width, set `document-line-length` to that width.
If it breaks them by hand, lower the rule to `suggestion` for them in `per-file-severity`.
