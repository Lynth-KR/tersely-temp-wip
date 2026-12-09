# `LuaCATS` against `LuaLS`

## What it measures

The role of each row of the doc comments of Lua files, as the `luacats` reader (`crates/proseloot/src/comments/doc_formats/luacats.rs`, `lua-doc-style = "luacats"`) decides it, against what `lua-language-server` (`LuaLS`) shows.
A description is prose, and fenced or indented code in it is code.
A tag, a type, a name and a link definition are markup, and so is a tail that `LuaLS` drops.
The text after a type (a tail) is prose, and the tool gives the column where it starts, which the comparison checks.
A description row gives no column.

## Why this way

`LuaLS` shows a doc comment in the hover of a symbol, and the function `core.hover.description` builds that text.
`lua-language-server --doc` exports only the globals, so `helper/docscript.lua` runs as its build script (`Lua.docScriptPath`) and calls the same function for every doc comment of every file.
It reads the description that the hover shows and not the `rawdesc` of the export.
`rawdesc` omits the `@*param*` and `@*return*` entries that the hover adds.
The blank line after each entry decides whether four spaces start a code block.
Three runs make the rows (`oracle.py`):

1. `scan` lists the lines that the doc comments of a file cover.
   It lists each text with its place: a description line, a tail comment, or the comment of a value of `---|`.
2. A copy of the tree gets the word `tsly<file>x<line>z` at the end of each of those text lines.
   `describe` prints the hover descriptions of the copy.
   No description shows a line that has text and no word.
   A head without text gets no word, so the word cannot become part of a type or a name.
3. `helper/mdcode.js` reads each description as CommonMark with markdown-it 14.3.3 (preset `commonmark`, the parser of the Markdown that the clients render) in the image `localhost/tersely-docdiff-node:22.23.5-jsdoc4.0.5-typedoc0.28.20`.
   It reads the description without the words, so a word cannot change a code fence, and it says which lines are code.

A row is prose when its word lands in a paragraph or a heading, code when it lands in a code block, and markup otherwise.
The column of a tail comes from the place that `LuaLS` gives, turned from bytes into characters.

A block of doc comments that no symbol follows has no hover.
The script gives such a block the description of a symbol that it binds to.
That symbol is a function when the block has `@param` or `@return`, and a local variable otherwise.
A comment after code binds to that code and is no part of such a block.

The oracle cannot see some text that `LuaLS` keeps.
Examples are the tail of `@class`, `@deprecated`, `@diagnostic`, `@cast` and `@as`, and the description lines before a `@field` that has a tail.
`oracle.py` gives such a row the role markup and a note.
The note is the reason of the excuse for a difference on that row.
When Tersely agrees with markup, the row counts as the same.

## How

`run.py` runs the three steps in the images `localhost/tersely-docdiff-lua:ldoc-e1dff24-luals-a58fc7b` (`LuaLS` `a58fc7b`) and the node image, which mount the tree read-only.
Tersely reads the same folder with `tersely debug roles --isolated`, which gives `luacats` as the style.
The comparison is `common/compare.py` with these excuses, and the report counts the rows of each:

- A tag whose value is a version, a date, a name or a reference is markup (ADR 22).
  Examples are `@see`, `@since` and `@version`, also where `LuaLS` shows their text.
- A table is markup, because its cells are no sentences (ADR 22).
- `body_roles` gives an HTML block no role, which is a known shared defect.
  A row in an HTML block is markup for the oracle.
- A tag of the documentation generator of Neovim (`@nodoc`, `@inlinedoc`, `@brief`, `@since`, `@eval`) that `LuaLS` does not know.
  A block with only such tags is no `LuaCATS` block for Tersely.
- `LuaLS` reads a plain `--` comment as a description too, and Tersely reads it as a plain comment, which no doc format decides.
- The notes of the oracle: text that `LuaLS` keeps and no hover description shows.

`run.py` names the cause of each difference that no excuse covers (`classify`), and the report counts them.
The classes are the defects listed below.

`generate.py` writes files of random doc blocks.
The blocks mix description text of several indents, fences, indented code, lists, headings, tables, link definitions and HTML.
They also mix the tags `@param`, `@return`, `@field`, `@class`, `@alias` with `---|` lines, `@type`, `@see` and `@deprecated`.
A type can span several lines, and the Neovim tags occur.
The tail after a type has the forms that `LuaLS` trims: plain, `#`, `@`, `--` and quoted.
A block with `@param` or `@return` binds to a function.
A batch of 100 files runs in one process of each tool, and a batch that differs stays in the output folder.

```sh
python3 -m differential.luals.run --corpus
python3 -m differential.luals.run --fuzz 3000 --seed 3
python3 -m unittest differential.luals.test_oracle
```

`corpora.toml` pins `lazy.nvim` v11.17.5 (`lua/`) and the Lua runtime of Neovim v0.12.7 (`runtime/lua/`) by their SHA-256.
The exit status is 1 while a difference is open.

## Results

The conditions are x86_64 Linux, podman 5.7.0, `LuaLS` `a58fc7b`, markdown-it 14.3.3, and the shared Tersely binary built from `release-0.0.5` at `1a60b23`.
The corpus run takes about 25 seconds.

| Input | Rows the same | Different | Excused | Missing |
|---|---|---|---|---|
| `lazy.nvim` v11.17.5, `lua/`: 54 files, 1,511 rows | 1,477 | 20 | 14 | 0 |
| Neovim v0.12.7, `runtime/lua/`: 128 files, 40,971 rows | 40,459 | 182 | 330 | 0 |
| 3,000 generated files, seed 3, 30 batches: 48,229 rows | 40,438 | 2,493 | 5,298 | 0 |

Tersely also gives rows that the oracle lacks: 8 rows of plain comments in Neovim and 34 in the generated files.

## Differences that no excuse covers

Each class is a difference between the reader and `LuaLS`.
The counts are the rows of the corpora (`lazy.nvim` and Neovim together) and of the generated files.
The generated files exaggerate the quoted tails, the `---|` lines and the lines of four dashes.

| Class | Corpora | Generated | Minimal input and the two roles | Layer |
|---|---|---|---|---|
| A cast in a block comment | 130 | 0 | `local x = f() --[[@as string]]`: `LuaLS` reads a cast (markup), and Tersely reads a plain comment (prose) | reader: the gate takes no block comment |
| A block with no known tag | 60 | 189 | `--- Intro.`, `---`, `---     indented`, `local a`: `LuaLS` gives code, and Tersely gives prose as a plain comment. Link definitions and fences in such a block fail the same way. | reader: the gate needs a known tag |
| A line of four dashes | 5 | 275 | `---Text.`, `----```lua`: `LuaLS` cuts one dash and gives prose, and Tersely gives code. A line of four dashes also splits the block. | shared layer: extraction |
| A `--@` row in the block | 3 | 0 | `---Desc.`, `--@param x integer`: `LuaLS` drops the row (markup), and Tersely gives prose | reader: the join of `--` rows |
| The comment of a `---\|` value | 1 | 359 | `---@alias A`, `---plain`, `---\| 'a' # own`: plain lines before a value line become its comment, and `LuaLS` drops the own comment (markup). Tersely gives prose. | reader |
| A row after a tail | 1 | 93 | `---Intro.`, `---`, `---   - item`, `---`, `---@param a string tail`, `---        capture`: the entry of the hover ends the list, so `LuaLS` gives code. Tersely gives prose. | reader: the block break after a tail |
| The same, for `@type` | counted in Other | counted in Other | `---@type Point Returns.`, `---    four spaces`: `LuaLS` adds only the tail of `@param` and `@return` as an entry, so the row continues the paragraph (prose). Tersely gives code. A link definition after such a tail gives markup in Tersely and prose in `LuaLS`. | reader: the block break after a tail |
| The start of a quoted tail | 0 | 1,374 | `---@param a number "Quoted."`: the start is 21 for `LuaLS` and 20 for Tersely | reader |
| The start after class generics | 0 | 122 | `---@class Foo<T> note`: the tail starts at `<T>` (14) for `LuaLS`, and Tersely starts it at 18 | reader |
| Other | 2 | 81 | A row after `@return Foo # text`, `---   plain`, `---   \|Dict\| tail`: `LuaLS` reads the last row as a value of `---\|` (markup), and Tersely gives prose. A tail that is only `>` is an empty block quote for markdown-it (markup), and prose for Tersely. | reader |
