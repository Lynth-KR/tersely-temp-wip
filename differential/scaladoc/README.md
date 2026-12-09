# Scaladoc comments against Scala 3 Scaladoc and Scala 2.13 Scaladoc

## What it measures

The harness compares the role of each row of the `/** */` comments of Scala files.
One side is the role that `Scaladoc` and `ScaladocWiki` (`crates/proseloot/src/comments/doc_formats/scaladoc.rs`) decide.
The other side is the HTML that the tools write.
`scaladoc-style = "markdown"` runs against Scala 3 with its default comment syntax, and `"wiki"` runs against Scala 2.13.
Paragraphs, lists and titles are prose.
Code blocks are code.
Tag heads, names, and text that the tool drops are markup.
The tools give no start column, so the comparison has none.

## Why this way

Both Scaladocs give HTML and no positions.
Scala 3 reads TASTy, so the code it documents must compile, and Cats needs its dependencies.
So the harness builds a stand-in for each file (`standin.py`): the doc comments at their own lines, each followed by a trivial `def`.
The words `tsly<line>z` of `common/marker.py` end each line that has text.
`oracle.sh` runs the tool on a folder of stand-ins in the image `localhost/tersely-docdiff-jvm:jdk21-scala3.11.0-RC1-20261208-7cb8343-scala2.13.18` (`../containers/jvm/`).
It writes a tar of the pages of the objects to its output.
`pages.py` reads the text nodes of the doc section of each member (`memberDocumentation` and `documentableBrief` in Scala 3, `fullcomment` and `shortcomment` in Scala 2):

- A word inside `<pre>` is code.
- A word elsewhere in the section is prose.
- A line whose word is missing is markup: the tool dropped its text or showed it elsewhere.

Tersely reads the original file, and the stand-in keeps the line numbers, so the rows join by path and line.

The stand-in changes a few things so that the tool shows what a real file shows:

- A line that holds only a structure gets no word, because the word changes it.
  Such lines are a code fence, `{{{` or `}}}`, a rule, a table delimiter and a link definition.
  So are a line of HTML tags and a tag with no text yet (`@param a`).
  A word goes inside a title, before the closing `=`, and before a closing `}}}` or `|`.
  The comparison has no row for these lines.
- The `def` has the parameters that `@param` and `@tparam` name, because Scala 2 shows the text of `@param` only for a parameter that exists.
- The `def` has `@deprecated` when the comment has the tag, in Scala 3 only.
  Scala 3 shows the text only for a marked member, and Scala 2 shows it only for an unmarked one.
- The stand-in drops the flags `sc:...` of a fence, because Scala 3 compiles such a snippet and the words fail it.
- The tags `@groupdesc`, `@groupname`, `@shortDescription` and `@constructor` show for a template and not for a member, so they have no row.
- A stand-in that the compiler rejects leaves the batch, and the run continues without it (`unread.txt`).

## How

`run.py` takes the files of a corpus in batches of at most 150 files and 2,500 doc comments.
It runs two batches at a time, and compares with `common/compare.py`.
`excuses.family` gives each `different` row a family, which names the defect that the row shows.
It decides from what the oracle knows of the line.
A reader defect stays `different`, so the exit status is 1 until someone fixes it.
The excuses are:

- ADR 22 makes the value of `@since`, `@version`, `@author`, `@see` and similar tags markup in every format.
- ADR 22 makes a table markup, because its cells are no sentences.
- The shared extraction takes a comment that starts with `/***` for a banner, and Scaladoc reads it as a doc comment.

`generate.py` writes objects with doc comments of random lines.
The lines are text, lists, titles of both syntaxes, fences, `{{{ }}}` blocks, indented code, tables, HTML, tags with text, links and variables.
The layouts are four forms of a star and the one-line form.
A tag that Scaladoc keeps once appears once in a comment.

```sh
python3 -m differential.scaladoc.run --corpus
python3 -m differential.scaladoc.run --fuzz 2000 --seed 1
python3 -m unittest differential.scaladoc.test_scaladoc
```

`corpora.toml` pins Cats v2.13.0 (the wiki syntax) and the library of Scala 3 at `7cb8343` (the Markdown syntax) by the SHA-256 of their archives.

## Results

The conditions are x86_64 Linux, podman, Scala 3 `3.11.0-RC1-bin-20261208-7cb8343-NIGHTLY`, Scala 2.13.18, and the build of `release-0.0.5` at 1a60b23.
Each corpus takes under one minute, and 2,000 generated files in each style take about six minutes.

| Input | Rows the same | Different | Excused | Missing |
|---|---|---|---|---|
| `wiki`, Cats v2.13.0: 835 files, 1,905 doc comments | 7,910 | 0 | 81 | 0 |
| `markdown`, `library/src` of Scala 3: 634 files | 27,683 | 766 | 260 | 0 |
| `wiki`, 2,000 generated files, seed 1 | 21,387 | 1,853 | 586 | 0 |
| `markdown`, 2,000 generated files, seed 1 | 21,273 | 1,979 | 574 | 0 |

The 81 excused rows of Cats are 69 of ADR 22 and 12 of the `/***` banner.
The excused rows of the other runs are all of ADR 22.
Tersely also gives rows that the oracle lacks: the lines with no word, plain comments, and the comments of other files.

### Defects

Each family shows the rows of the `library/src` run and of the generated files (markdown, wiki).
The inputs are minimal, and the tool and Tersely are run on them.

| Family | Library | Fuzz | Input | Tool | Tersely |
|---|---|---|---|---|---|
| text after `@define` or `@usecase` | 251 | 675, 664 | `@define a b` then `@param n c` | the compiler cuts the comment at the first such line: markup | prose |
| text after the head of a markup tag | 2 | 1,020, 1,177 | `@author a` then `more` | markup | prose |
| text that `cleanHtml` takes for a tag | 101 | 146 | `if 0 <= n`, a line, `and n >= 1` | the tool drops `<` up to the next `>`: markup | prose |
| `sc-hidden` snippet | 173 | 0 | a fence ```` ```scala sc-hidden ```` with code | not rendered: markup | code |
| lines `//{` and `//}` of a snippet | 60 | 0 | a fence with `//{`, code, `//}` | not rendered: markup | code |
| fence after text in a line | 81 | 0 | `Text ```` , code, a closing fence, `After.` | code, then prose | prose, then code (the closing fence opens one) |
| indented fence in the text of a tag | 54 | 1 | `@return x`, then a fence indented by nine columns | code | prose |
| indented text of a tag | 24 | 63, 1 | `@param n`, then `indented text` indented by ten columns | prose | code |
| YAML front matter | 0 | 31 | a first line `---`, then text | dropped up to the closing `---`: markup | prose |
| fence after a `<p/>` line | 13 | 0 | `<p/>`, text, a fence with code, a closing fence | code | prose |

Another 7 rows of the library are one family: a closing fence followed by text in the same line (```` ```   * ````), which the tool reads as closing and Tersely does not.
Two are `@param private[immutable] val key`, whose name the stand-in cannot declare.
The generated files hold 43 and 11 rows of odd combinations, such as `---` first in the text of a tag, and the run does not reduce them.
