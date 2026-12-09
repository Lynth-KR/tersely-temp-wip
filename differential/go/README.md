# Go doc comments against `go/doc/comment`

## What it measures

The role of each row of the doc comments of Go files, as `GoDoc` (`crates/proseloot/src/comments/doc_formats/go.rs`) decides it, against the blocks of `go/doc/comment`.
Paragraphs, headings and lists are prose.
Code blocks are code.
Link definitions and directives are markup.
The doc comments are those of the file, of the `import`, `const`, `type` and `var` declarations, and of the functions.
The tool gives no start column, so the comparison has none.

## Why this way

`go/doc/comment` is the tool of Go, and `go/ast` gives the text of a comment group (`CommentGroup.Text`) before the parser reads it.
Both give text and blocks without positions.
The helper (`helper/main.go`) appends the word `tsly<line>z` to each line that has text, as `common/marker.py` names it.
It reads in which block each word lands.
A marked line that lands in no block is a directive or a link definition.
`Text` drops a directive, and the parser takes a link definition out of the blocks.

The helper reads line numbers with `PositionFor(pos, false)`, because a `//line` directive changes the line that `Position` gives.
The parser reads a final `{` or `\` as the start of a code block that lacks its indent.
The helper puts the word before such a character, so that the rule stays in force.
A line that holds only that character is the one case that the word changes.

## How

`run.py` runs the helper in the image `localhost/tersely-docdiff-go:1.27.4` (`../containers/go/`), which mounts the corpus read-only.
Tersely reads the same folder with `tersely debug roles --isolated`.
The comparison is `common/compare.py` with these excuses, and the report counts the rows of each:

- A directive such as `//go:noinline` is no text in Go, and a row cannot disappear, so Tersely reads it as a blank row.
  The rows around a directive in one run of lines can differ for the same reason.
  Go joins them, and Tersely ends the paragraph at the blank row.
- Tersely extracts the preamble of `import "C"` as C code and not as a comment, so it has no rows.
- `cmd/compile/doc.go` and `text/template/doc.go` have a `/* */` comment that a `*/` ends, followed by `//` lines.
  Go reads them as one comment, and Tersely reads two blocks.

`generate.py` writes files of random doc comments from the shapes that the Go parser tells apart.
The shapes are text, blank lines, indented code, lists, headings, link definitions, directives, braces, Unicode text and trailing space.
A batch of 100 files runs in one process of the helper and one of Tersely.
A batch that hangs or differs stays in the output folder.

```sh
python3 -m differential.go.run --corpus go-stdlib
python3 -m differential.go.run --fuzz 3000 --seed 1
```

`corpora.toml` pins the source archive of Go 1.27.4 by its SHA-256.

## Results

The conditions are x86_64 Linux, podman 5.7.0, the image of Go 1.27.4, and the release build of this repository.
The corpus run takes about 30 seconds, and 3,000 generated files take about 100 seconds.

| Input | Rows the same | Different | Excused | Missing |
|---|---|---|---|---|
| the standard library of Go 1.27.4: 41,457 doc comments in 4,502 files, 129,534 rows | 122,289 | 0 | 7,245 | 0 |
| 3,000 generated files, seed 3, 30 batches | 46,975 | 0 | 1,749 | 0 |

The excused rows of the standard library are 4,728 directive rows and 2,384 rows of `import "C"` preambles in 116 files.
The other 133 rows are in the two files with two blocks.

Tersely also gives 341,766 rows that the helper does not.
Of these, 339,171 are rows of plain comments.
2,508 are rows of Go comments in `testdata` folders, which the helper skips.
87 are rows of the Python and JavaScript files in the standard library.
