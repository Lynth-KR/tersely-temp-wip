# Doxygen comments against Doxygen 1.18.0

## What it measures

The role of each row of the doc comments of C and C++ files, as `Doxygen` (`crates/proseloot/src/comments/doc_formats/doxygen.rs`) decides it.
The oracle is what Doxygen does with the text of the row.
Prose is text that Doxygen renders as text.
Code is text in a `programlisting`, a `verbatim` block or a formula.
Markup is a row whose text Doxygen does not show.
The doc comments are the block comments of `/**` and `/*!` and the runs of `///` and `//!` lines.
The tool gives no start column, so the comparison has none.

## Why this way

The XML of Doxygen has `<para>`, `<programlisting>` and `<parameterlist>`, and no line numbers of comments.
The helper (`helper/roles.py`) appends the word `tsly<k>z` to each comment line that has text, as `common/marker.py` names it.
`k` counts the lines over the whole run, because one Doxygen run reads all files and merges their entities.
Doxygen reads the marked copies, and the helper reads in which element each word lands.
A word in a code element makes the line code, a word in other text makes it prose, and a missing word makes it markup.
A comment of which no word appears is not an attached doc comment, so it gives no row.
A fence of Markdown gets no word.
A word after the closing fence keeps the block open.
Its row has the role of the nearest line of its comment that has a word, when that line is code, and markup otherwise.

The word is the only text of a row that has none.
So a row with only a command and its words, or only HTML tags, is prose for the helper.
The word lands as the text of the command.
The first line of a verbatim block is the word after its begin command.
The report counts these rows as excused, by reason.

## How

`run.py` runs the helper in the image `localhost/tersely-docdiff-doxygen:1.18.0` (`../containers/doxygen/`), which mounts the corpus read-only.
Doxygen runs with `EXTRACT_ALL`, `RECURSIVE`, no preprocessing and XML output.
Tersely reads the same folder with `tersely debug roles --isolated`.
The comparison is `common/compare.py` with these excuses, and the report counts the rows of each:

- ADR 22: Tersely reads the value of `@see`, `@sa`, `@since`, `@version`, `@date`, `@author` and the like as markup.
  Doxygen renders it as text.
- The word of the helper is the only text of a row that holds a command with its words, or HTML tags.
- The word of the helper is the first line of the verbatim block that a begin command opens.
- Doxygen keeps the text of `\dot`, `\msc`, `\startuml` and `\mermaid` out of the XML.
- The word of the helper ends a row inside a link target, where it is no text.

`generate.py` writes files of random doc comments.
The shapes are text, blank lines, block commands, value commands, verbatim blocks, sections, indented and fenced code, lists, HTML tags and inline commands.
A batch of 50 files runs in one process of the helper and one of Tersely.
A batch that hangs or differs stays in the output folder.
The helper runs under Python 3.12 of the image, so it uses no later syntax.

```sh
python3 -m differential.doxygen.run --corpus skia-include fmt spdlog
python3 -m differential.doxygen.run --fuzz 300 --seed 3
```

`corpora.toml` pins the archives by their SHA-256: the headers of Skia (`e81c32d`, BSD-3-Clause), fmt 11.2.0 and spdlog 1.15.3 (both MIT).

## Results

The conditions are x86_64 Linux, podman, the image of Doxygen 1.18.0, and the release build of this repository.
Doxygen needs about 90 seconds for the headers of Skia, and a few seconds for the other inputs.

| Input | Rows the same | Different | Excused | Missing |
|---|---|---|---|---|
| the headers of Skia: 13,493 rows | 13,478 | 7 | 8 | 0 |
| fmt 11.2.0: 324 rows | 323 | 0 | 1 | 0 |
| spdlog 1.15.3: 338 rows | 337 | 0 | 1 | 0 |
| 300 generated files, seed 3, 6 batches: 3,714 rows | 3,110 | 17 | 587 | 0 |

The 8 excused rows of Skia are the rows `/** \file SkColor.h` and `/** \enum SkAlphaType`.
The 7 different rows of Skia are in two places.
In `SkPaint.h:631-633`, Doxygen reads the `@param` rows after a code block as code.
In `SkPathBuilder.h:736-737` and `755-756`, Doxygen reads indented rows as text, where the rule of indented code gives code.
Of the 17 different rows of the generated files, 11 are an indented row after a blank row.
Doxygen and the rule of indented code disagree on text and code there.
An example is `///     x = f(when)` after `\param[in] x error` and a blank row.
Six are the rows after a value command and an unknown command (`\version 2`, then `@whatever ...` and text rows).
Doxygen ends the value paragraph there, and Tersely does not.

Tersely also gives 26,471 rows of Skia that the helper does not.
196 of them are doc comments that Doxygen did not attach to an entity.
