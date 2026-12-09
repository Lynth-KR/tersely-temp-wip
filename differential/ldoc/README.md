# LDoc comments against LDoc

## What it measures

The role of each row of the doc comments of Lua files, as the reader `LDoc` (`crates/proseloot/src/comments/doc_formats/ldoc.rs`) decides it, against what LDoc renders.
Each style meets the `format` of `config.ld` that it names.
`lua-doc-style = "ldoc"` meets `plain`, and `"ldoc-markdown"` meets `markdown`, the `markdown` rock 0.34 (markdown.lua), which the reader ports (`crates/proseloot/src/comments/doc_formats/ldoc/markdown_lua.rs`).
`"ldoc-commonmark"` has no comparison, because LDoc renders `commonmark` with the `cmark` binding and the image lacks it.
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
- The word that the helper appends makes a line of `- - -` a list item for `markdown.lua`, where it is a ruler without the word.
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
- In `ldoc-markdown`, the page shows a `<pre>` element in a paragraph as code.
  The port protects an HTML block only at the first column, as `markdown.lua` does (the same defect as open defect 3).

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
   This holds in `ldoc-markdown` too for a `<pre>` element that does not start at the first column of the text.

   ```lua
   --- Does it.
   -- <pre>
   -- x = 1
   -- </pre>
   ```

4. LDoc strips the summary and the value of a tag, and it shows the description after the summary as one text.
   An indent at the start gives prose in LDoc and code in Tersely (reader).

   ```lua
   ---     indented first line
   -- more
   ```

5. LDoc joins the description to the summary with a space, and Tersely hands the formatter the summary and the description each on its own (reader).
   So `markdown.lua` sees a text line before a list that starts the description, and it starts no list there.
   LDoc gives code for the indented line, and Tersely gives prose.
   Most of the different rows of the generated files and the 8 rows of LDoc come from this.

   ```lua
   --- Does it.
   --   * a
   --     b
   ```

   Without a sentence end, the blank line after the summary goes too.

   ```lua
   --- Does it
   --
   --   - a
   --   b
   --       c
   ```

The oracle also gives differences that are no defect.
The word that it appends turns the ruler `- - -` into a list item, so the oracle gives prose for the indented line below it.
Without the word, `markdown.lua` gives code, as Tersely does.

```lua
--- Module summary.
-- @module m

--- Error?
--
-- - - -
--       code
function f() end
```

## Results

The conditions are x86_64 Linux, podman, LDoc `e1dff24` (1.5.0), Lua 5.4.6 and `markdown` 0.34-1.
A run of both corpora and 1000 generated files (seed 3) for one style takes about 100 seconds.

| Input | Style | Same | Different | Excused | Missing |
|---|---|---|---|---|---|
| Penlight 1.15.0, 114 files, 3431 rows | ldoc | 3356 | 16 | 59 | 0 |
| | ldoc-markdown | 3356 | 1 | 74 | 0 |
| LDoc `e1dff24`, 73 files, 1551 rows | ldoc | 1405 | 26 | 120 | 0 |
| | ldoc-markdown | 1392 | 29 | 130 | 0 |

Every different row of the corpora belongs to an open defect or to the word of the oracle.
With `--name-defects`, `ldoc-markdown` has 0 different rows in Penlight and 8 in LDoc (open defect 5, in `ldoc/builtin/lpeg.lua`), and 75 and 151 excused rows.
Penlight has 1 row of defect 2 and 7 rows of defect 3 for `ldoc-markdown`, and 15 rows of defect 3 for `ldoc`.
LDoc has these rows for `ldoc` and for `ldoc-markdown`.
Defect 1 has 11 and 16, defect 2 has 5 and 5, and defect 3 has 10 and 10.

The 1000 generated files (seed 3, 5 batches of 200) give 17544 same rows and 1961 excused rows in `ldoc`.
In `ldoc-markdown` they give 17193 same rows, 1155 different rows and 1157 excused rows.
With the open defects named, `ldoc-markdown` has 49 different rows and no missing row.
They come from defect 5 and from the word of the oracle.
Without the names, each batch has 176 to 220 different rows in `ldoc` and 218 to 247 in `ldoc-markdown`.
The oracle failed on 7 to 14 of 200 generated files in each batch, where LDoc stops on random tags.

`lunamark` gives prose where `markdown` gives code on 55 of 3431 rows of Penlight and 25 of 995 rows of LDoc.
No other role changes.

Tersely also gives rows that the oracle lacks.
These are comments that LDoc does not read, and the banner lines (18 in Penlight, 77 in LDoc).
