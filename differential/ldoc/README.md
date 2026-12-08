# LDoc comments against LDoc

## What it measures

The role of each row of the doc comments of Lua files, as the reader `LDoc` (`src/comments/doc_formats/ldoc.rs`) decides it, against what LDoc renders.
Each style meets the `format` of `config.ld` that it names.
`lua-doc-style = "ldoc"` meets `plain`, and `"ldoc-markdown"` meets `markdown`, the `markdown` rock 0.34 (markdown.lua).
LDoc gives no column, so the comparison has no prose start.

## Why this way

LDoc writes HTML, and the item tables of `--filter pl.pretty.dump` hold the raw text without the rendering.
The roles come from the pages, because the formatter decides what is code.
The helper (`helper/ldocroles.lua`) appends the word `tsly<line>z` to each line of a doc comment that has text, as `common/marker.py` names it.
It runs LDoc with `all = true` and reads where the words land in the pages (`oracle.py`):

- A word in a `<pre>` is code.
- A word in a name, a type or a section heading of the template is markup.
- A word elsewhere in the text is prose.
- A word that no page holds comes from a line that LDoc drops, and the row says markup.

The notes of `notes.txt` tell markup that the template shows from markup that LDoc dropped.
The summary table and the navigation repeat other text, so the oracle skips them.

A word takes the place of text and can change LDoc.
The helper leaves four kinds of line without a word.
These are a line of dashes only, the opener of a `--[[--` block without text, and the closer of a block.
The fourth is a tag line without text in its value, such as `@param x` or `@usage`.
The head of a tag can continue on the next row, so the helper tracks the missing type and name.
The oracle reads each such line as markup.

What the oracle cannot see:

- LDoc keeps no item for some comments, and shows `@param` and `@field` by the kind of the code that follows.
  Tersely does not read code, so the harness excuses these.
- The oracle config has no alias or custom tag, so `@array` and `@ret` of Penlight are unknown tags on both sides.
- The image has `markdown` and `lunamark` only, not `discount` or `commonmark`.
- A file that LDoc fails on has no rows (2 of 75 files of LDoc: an `@include` of a missing file, and a second `@module`).

## How

`run.py` runs the helper in `localhost/tersely-docdiff-lua:ldoc-e1dff24-luals-a58fc7b` for each batch of 50 files, with a limit of 10 seconds for each file.
Tersely reads the same files with `tersely debug roles` and a configuration with the style.
`excuses.py` lists the excuses, and the report counts the rows of each:

- LDoc renders nothing of the comment (no declaration that it reads follows).
- ADR 22 makes the value of `@author`, `@copyright`, `@release` and `@license` markup.
- ADR 22 makes the summary of a section a title, so prose.
- LDoc shows `@field` only for an item that is no function, and the parameters and returns only for a function.
- LDoc keeps the last text of two `@param` tags with one name, and shows `x.y` only under `x`.
- In `ldoc-markdown`, a `<pre>` block has no role (`body_roles`, known shared defect).

`--name-defects` also sorts the open defects below into excused rows, so that a new difference shows.
`--processors` compares the roles of `markdown` and `lunamark`.
`generate.py` writes files with a module comment and items with random comments: summaries, descriptions, tags, unknown tags, banners, `--[[--` blocks, indents and Markdown.

```sh
python3 -m differential.ldoc.run --corpus --processors
python3 -m differential.ldoc.run --fuzz 1000 --seed 3 --name-defects
python3 -m unittest differential.ldoc.test_ldoc
```

`corpora.toml` pins Penlight 1.15.0 and the sources of LDoc at `e1dff24` by SHA-256.

## Open defects

Each defect has a minimal input, the role of LDoc and the role of Tersely.
The lines after `---` of an input follow a module comment.

1. Tersely reads no `--[[--` block as an LDoc comment.
   This is a defect of the shared layer, because the row lacks the marker.
   LDoc gives markup for `@usage` and code for its lines, and Tersely gives prose.

   ```lua
   --[[--
   Does it.
   @usage
       v = 1
   ]]
   ```

2. A comment that opens with a banner of 4 or more dashes is no LDoc comment for Tersely.
   This is a defect of block grouping by marker and of `matches_block`.
   LDoc gives markup for `@see`, and Tersely gives prose.

   ```lua
   ----------
   --- Does it.
   -- @see other
   ```

3. The text of `ldoc` is HTML, so LDoc gives code for a `<pre>` block, and Tersely gives prose (reader).

   ```lua
   --- Does it.
   -- <pre>
   -- x = 1
   -- </pre>
   ```

4. The processors `markdown` and `lunamark` read no fence of backticks as code, and Tersely does (reader).
   LDoc gives prose, Tersely gives code, and the rows after the fence differ too.

   ```lua
   --- Does it.
   -- ```lua
   -- return 1
   -- ```
   ```

5. The processor `markdown` reads a line with an indent of four columns as code right after text, and Tersely reads prose (reader).
   `lunamark` gives prose.

   ```lua
   --- Does it.
   -- Text
   --     more
   ```

6. LDoc strips the summary and the value of a tag, and joins the description to the summary.
   An indent at their start gives prose in LDoc and code in Tersely (reader).

   ```lua
   ---     indented first line
   -- more
   ```

7. After the line `- - -`, and in a few list cases, an indented row is code in Tersely and prose in `markdown` (reader).

   ```lua
   -- - - -
   --     code?
   ```

## Results

The conditions are x86_64 Linux, podman, LDoc `e1dff24` (1.5.0), Lua 5.4.6, Tersely `1a60b23` and `markdown` 0.34-1.
A run of both corpora and 1000 generated files (seed 3) for both styles takes about 100 seconds.

| Input | Style | Same | Different | Excused | Missing |
|---|---|---|---|---|---|
| Penlight 1.15.0, 114 files, 3431 rows | ldoc | 3356 | 16 | 59 | 0 |
| | ldoc-markdown | 3356 | 1 | 74 | 0 |
| LDoc `e1dff24`, 73 files, 1551 rows | ldoc | 1405 | 26 | 120 | 0 |
| | ldoc-markdown | 1377 | 44 | 130 | 0 |

Every different row of the corpora belongs to an open defect.
With `--name-defects`, the corpora have 0 different rows, and 75, 75, 146 and 174 excused rows.
Penlight has 15 rows of defect 3 and 1 row of defect 2.
LDoc has these rows for the two styles.
Defect 1 has 11 and 10, defect 2 has 5 and 5, defect 3 has 10 and 0, and defect 5 has 0 and 29.

The 1000 generated files (seed 3, 5 batches of 200) give 17544 same rows and 1961 excused rows in `ldoc`.
In `ldoc-markdown` they give 16081 same rows and 3424 excused rows.
With the open defects named, no row is different or missing.
Without the names, each batch has 176 to 220 different rows in `ldoc` and 426 to 484 in `ldoc-markdown`.
The oracle failed on 7 to 14 of 200 generated files in each batch, where LDoc stops on random tags.

`lunamark` gives prose where `markdown` gives code on 55 of 3431 rows of Penlight and 25 of 995 rows of LDoc.
No other role changes.

Tersely also gives rows that the oracle lacks.
These are comments that LDoc does not read, and the banner lines (18 in Penlight, 77 in LDoc).
