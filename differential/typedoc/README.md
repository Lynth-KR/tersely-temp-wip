# TypeScript doc comments against `TypeDoc` 0.28.20

The harness shares `marks.js`, the excuses and the generator with `../jsdoc/`.

## What it measures

The role of each row of the `/** */` comments of TypeScript and TSX files, as `TypeDoc` (`crates/proseloot/src/comments/doc_formats/typedoc.rs`) decides it, against `typedoc --json`.

- `TypeDoc` gives a comment as parts: `text`, `code` and `inline-tag`.
  A row in a `code` part that starts with a fence is code.
  A row in a text part is prose.
  The helper also renders the text parts with the `markdown-it` of `TypeDoc` (`html` and `linkify` on).
  A row in a `<pre>` of the rendering is code too: an indented block or an HTML block.
- The rows of `@example` are code, because `TypeDoc` puts them in a fenced `code` part.
- `TypeDoc` drops some text: a modifier tag alone, a duplicate `@typeParam`, a comment on a symbol that it does not document.
  Such text gives no row.
- Unknown tags give prose, and `@license` and `@jsx` are values.
- The harness compares the start column of the prose for a row whose text `TypeDoc` keeps as it is in the source.

## Why this way

`typedoc --json` has no position inside a comment.
The helper (`helper/typedocroles.js`) marks the lines as `../jsdoc/README.md` describes.
Then it reads where the words land in the parts of each comment.
The parts are the summary, the content of each block tag and the `elementSummaries` of a union.
It finds the doc comments with the TypeScript scanner (`getLeadingCommentRanges` and the rule of `isJSDocLikeText`).
It also finds the rows in a fence that never ends, because a bare tag row there is no tag.
A bare tag gets no word, because a word after `@internal` becomes text of the block before it.
`@example <caption>...</caption>` gets its word inside the caption.

## How

`run.py` runs the helper in the same image as the harness of JSDoc, with `--excludePrivate false`, `--excludeProtected false`, `--excludeInternal false`, `--excludeNotDocumented false` and `--skipErrorChecking`.
Tersely reads the same files with `tersely debug roles --isolated`.
The excuses are those of `../jsdoc/README.md`.
The value tags also include `@category`, `@group`, `@document`, `@module`, `@extends`, `@augments` and `@import`.
They include `@satisfies`, `@sortStrategy`, `@this`, `@type` and `@inheritDoc` too.
Their content is a name, a label or a type.

```sh
python3 -m differential.typedoc.run --corpus zod typedoc-src
python3 -m differential.typedoc.run --fuzz 2000 --seed 3
```

`corpora.toml` pins `zod` at `9758cb6` (all `.ts`, `.tsx`, `.mts` and `.cts` files) and `typedoc-src`, the `src/lib` folder of `TypeDoc` v0.28.20.

## Results

The conditions are those of `../jsdoc/README.md`, with `TypeDoc` 0.28.20 and TypeScript 6.0.3.
The corpora take 15 seconds, and 2,000 generated files take about 30 seconds.

| Input | Rows the same | Different | Excused | Missing |
|---|---|---|---|---|
| zod: 334 of 481 doc comments in 517 files | 521 | 0 | 0 | 0 |
| typedoc-src: 762 of 862 comments in 191 files | 1,764 | 12 | 105 | 0 |
| 2,000 generated files, seed 3, 20 batches | 29,828 | 147 | 4,746 | 0 |

`TypeDoc` documents only the comments on exported symbols.
Tersely also gives the rows of these comments (329 rows in zod).

### The differences

| Shape of the row | Input that shows it |
|---|---|
| Tersely reads a tag line that holds only its head as prose, and `TypeDoc` as markup | `@param name` (typedoc-src: 12 rows), `@async` or `@static` alone, followed by another tag |
| a modifier tag on its own row stays in the block before it, and `TypeDoc` removes it and leaves a blank line | `@example`, `add(1, 2);`, `@internal`: Tersely reads `@internal` as code |
| the summary starts with indented text: `TypeDoc` trims the first indent, so there is no code block, and Tersely reads code | `*     First.` as the first row of the comment |
| a tab after the `*` of the margin: `TypeDoc` keeps the tab (indented code), and Tersely removes it | `*<TAB>Text.` after a blank row |
