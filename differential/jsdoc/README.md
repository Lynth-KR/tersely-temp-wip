# JavaScript doc comments against JSDoc 4.0.5

This folder holds the harness of JSDoc and the code that the harness of `TypeDoc` shares (`../typedoc/`).

## What it measures

The role of each row of the `/** */` comments of JavaScript files, as `JsDoc` (`crates/proseloot/src/comments/doc_formats/jsdoc.rs`) decides it, against `jsdoc -X`.
Both styles of `js-doc-style` run.
The style `jsdoc` takes the description as HTML.
The style `jsdoc-markdown` runs the plugin `plugins/markdown`, whose parser is `markdown-it`.

- The text that JSDoc renders is prose.
  That is the description, the text of `@param` and `@returns`, `@deprecated`, `@todo` and `@summary`.
- Tag heads, types and names are markup.
- `@example` bodies are code.
- In the style `jsdoc`, a row that touches a `<pre>` element, or a `<code>` element that spans rows, is code.
  In the style `jsdoc-markdown`, a row in the `<pre>` of the rendered description is code.
- JSDoc drops some text: a duplicate tag, a tag whose type does not parse, a comment that no symbol holds.
  Such text gives no row.
  The statistics of the helper count the dropped comments and rows, and Tersely's rows for them are extra rows.
- The harness compares the column where the prose starts for a row that follows a tag head, in the style `jsdoc` only.

## Why this way

`jsdoc -X` gives the doclets as JSON, with positions for the block only.
The helper (`helper/jsdocroles.js`) appends the word `tsly<file>x<line>z` to each line of each doc comment that has text (`helper/marks.js`).
`common/marker.py` names the same word without the file number, and one run feeds many files to the tool.
The helper copies the files and runs `jsdoc -X -l` on the copies.
Then it reads which doclet field holds each word.
It parses the files with the `@babel/parser` of JSDoc and the options of its `astbuilder.js`, so it finds the comments that JSDoc finds.

A word can change what the tool does, so the helper leaves some lines without a word.

- A line that holds only a tag gets none, because the word becomes the value of the tag.
  `@class Name` gets none, because the word makes the text a description.
- In the style `jsdoc-markdown`, a line that the word turns into another Markdown construct gets none.
  These are a fence, a table delimiter row and a thematic break.
  The role of a fence line comes from the lines next to it in the same tag.
  A link definition without a title gets the word as its title.
  The word then shows in the output only when the line is no definition.
  The word of a table row goes into its last cell.
- A tag line whose only text is its head (`@param {T} name`) gets the word as its description.
  The helper reads such a row as markup.
- A tag whose text the word turns into an invalid type makes `jsdoc` log an error and drop the tag.
  The helper takes the words from the error message and gives those rows no role.

## How

`run.py` runs the helper in `localhost/tersely-docdiff-node:22.23.5-jsdoc4.0.5-typedoc0.28.20` (`../containers/node/`), with the corpus read-only.
Tersely reads the same files with `tersely debug roles --config`, where the configuration holds `js-doc-style`.
The report counts the rows of each excuse.
The excuses are these.

1. By ADR 22, Tersely reads the value of a tag as markup, and JSDoc renders it.
   The tags are `@since`, `@see`, `@author`, `@copyright`, `@license` and `@version`.
2. By ADR 22, a table is markup.
3. A known shared defect: a `*/` row and the `/**` row of the next comment give no break.
   Two adjacent comments are one block.
4. A known shared defect: `body_roles` gives an HTML block no role.
   A `<pre>` in the style `jsdoc-markdown` is prose.

`generate.py` writes files of random comments.
The rows come from these shapes: description text, tags with types and names, tags over several rows, examples, HTML, fences, indented code and lists.
The other shapes are tables, link definitions, quotes, inline tags and bare tags.
Each comment documents an export, so JSDoc keeps the comment.
A batch of 100 files runs in one process of the helper and one of Tersely, for each style.
The report of each run (`report.txt`) starts with the statistics of the helper.
It then groups the differences by shape: the two roles, the kind of row and the tag.

```sh
python3 -m differential.jsdoc.run --corpus lodash jsdoc-lib
python3 -m differential.jsdoc.run --fuzz 2000 --seed 3
python3 -m differential.jsdoc.run --fuzz 500 --seed 3 --style jsdoc-markdown
```

`corpora.toml` pins the archives by SHA-256.
`lodash` is at `2b5e6f7` (4.18.1), all files of the repository without `node_modules`.
`jsdoc-lib` is the `lib` folder of the npm package `jsdoc` 4.0.5, whose comments hold fences, lists and code spans.
No pinned project that runs the plugin `markdown` is among them, so the style `jsdoc-markdown` has `jsdoc-lib` and the fuzz.

## Results

The conditions are x86_64 Linux, podman 5.7.0, the image above (JSDoc 4.0.5, Node 22.23.5), and the release build of Tersely at 1a60b23.
The corpora take 5 seconds, and 2,000 generated files take about 40 seconds for each style.

| Input | Style | Rows the same | Different | Excused | Missing |
|---|---|---|---|---|---|
| lodash: 1,708 of 1,715 doc comments in 54 of 55 files | `jsdoc` | 16,032 | 16 | 764 | 0 |
| lodash | `jsdoc-markdown` | 16,032 | 16 | 764 | 0 |
| jsdoc-lib: 283 of 291 comments in 41 files | `jsdoc` | 1,099 | 14 | 21 | 0 |
| jsdoc-lib | `jsdoc-markdown` | 1,099 | 14 | 21 | 0 |
| 2,000 generated files, seed 3, 20 batches | `jsdoc` | 31,481 | 945 | 3,029 | 0 |
| 2,000 generated files, seed 3 | `jsdoc-markdown` | 29,690 | 287 | 4,559 | 0 |

One file of lodash does not parse (`vendor/firebug-lite`).
JSDoc drops 7 comments of lodash and 8 of `jsdoc-lib`.
Tersely also gives rows that the oracle lacks.
In lodash these are 314 rows of the dropped doc comments and 6,092 rows of plain comments.

### The differences

| Shape of the row | Input that shows it |
|---|---|
| Tersely reads a tag line that holds only its head as prose, and JSDoc as markup | `@param {string} a`, followed by another tag (`jsdoc-lib`: 14 rows) |
| Tersely reads `@constructor` as the description of a class, and JSDoc does so for `@class` only | `@constructor` on its own row (lodash: 16 rows) |
| `@type {T}` followed by text: JSDoc keeps the text as the description, Tersely reads markup | `@type {string}` and the next row `Text.` |
| a `<code>` element over several rows in the style `jsdoc` is code in JSDoc, and Tersely reads only `<pre>` as code | `<code>`, `add(1, 2);`, `</code>` on three rows |
| Tersely reads the first row of the text of a bare `@class` as prose, even when it opens `<pre>` | `@class`, then `<pre><code>x` |
| the description starts with indented text: JSDoc trims the first indent, so there is no code block, and Tersely reads code | `*     First.` as the first row of the comment, in the style `jsdoc-markdown` |
| a tab after the `*` of the margin: JSDoc keeps the tab (indented code), and Tersely removes it | `*<TAB>Text.` after a blank row, in the style `jsdoc-markdown` |
