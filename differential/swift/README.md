# Swift doc comments against the compiler, swift-markdown and `DocC`

## What it measures

The harness compares the role of each row of the `///` and `/** */` doc comments of Swift files.
One side is `SwiftDoc` (`crates/proseloot/src/comments/doc_formats/swift.rs`), and the other side is the doc comment that `DocC` reads.

- Prose rows are paragraphs, lists, headings, tables, the text of callouts and asides, and the text of Doxygen commands.
- Markup rows are the head of a callout (`- Returns:`, `- Parameter x:`, `- Note:`), the tag of a block quote (`> Note:`), and the head of a Doxygen command.
  They also include the syntax of a block directive, a link definition, an HTML block, and text that `DocC` extracts and never renders.
- Code rows belong to indented code blocks and to fenced code blocks.

The oracle gives the column where the prose starts for a row with a head or a `>` marker, and the harness compares it.

## Why this way

A doc comment of a symbol reaches `DocC` in three steps, and the oracle follows all three.

1. The compiler cuts the markers and the art of a `/** */` block.
   `LineList::str` then drops the indent of the first non-empty line from every line.
2. The symbol graph holds each line of the comment with its source range.
3. `DocC` cuts the common indent (`linesWithoutLeadingWhitespace`) and parses the lines with swift-markdown.
   The parse uses the options of `DocumentationNode`: block directives, symbol links and Doxygen commands.
   `DocumentationMarkup` then splits the discussion into sections and runs `TaggedListItemExtractor`.

The helper `docroles` (`../containers/swift/docroles/`) runs in the image `localhost/tersely-docdiff-swift:2026-12-01-a`.
The image builds it in debug mode against the swift-docc and swift-markdown checkouts.
So `@testable import SwiftDocC` reaches the internal types.
The helper calls `linesWithoutLeadingWhitespace`, `Document(parsing:options:)`, `DocumentationMarkup`, `TaggedListItemExtractor` and `Aside` themselves.
These tools give the following answers.

- Which top-level list items the extractor took out of the discussion: the items that `DocumentationMarkup` no longer holds.
- Which of those items are asides (`Aside.Kind.allCases`).
- Which items the extractor keeps as `otherTags`, which `DocC` never renders.
- Which block quotes have a tag (`Aside(_:)`).
- The code blocks, HTML blocks, block directives and Doxygen commands of the tree.

The helper decides these points itself.

- The column where the head of a callout ends: the first colon of its first text, and the blanks after it.
  The helper checks that column against the text that `DocC` keeps after the head (`Return.contents`, `Parameter.contents`, `Aside.content`).
  It reports a mismatch on the error output, and no run below gave one.
- Which words start an outline (`Parameters`, `DictionaryKeys` and the others), because `TaggedListItemExtractor` keeps that decision private.
  For `Parameter` the helper checks the choice against `isStandalone`.
- Which lines are link definitions.
  cmark takes them out of the tree, and swift-markdown numbers the lines after them wrongly.
  So a definition is a line of the shape `[label]:` whose label no text of the tree holds.
  A label that has one definition and also stands as text in a paragraph of the same comment reads as text.
- The column of the text after the `>` markers of a block quote.
  swift-markdown loses the blanks that its directive parser takes off a line, so the line gives the column.

A row that `DocC` extracts and never renders is markup in the oracle.
These are the text of an outline item (`- Parameters: x`), an item that the extractor keeps as `otherTags`, and the HTML.

The oracle cannot see these things.

- Comments of no symbol, such as comments in function bodies.
- Declarations that the symbol graph omits: `unavailable` declarations, inactive `#if` branches, and files that the build does not compile.
  Tests, benchmarks and modules that `Package.swift` does not list belong to the last kind.
  Tersely reads these comments, so the report counts their rows as extra.
- What `DocC` does with the sections after `DocumentationMarkup`, such as the rendering of a topics list.

## How

`run.py` mounts the corpus read-only in the container and copies it to a writable folder there.
A package runs `swift package dump-symbol-graph --minimum-access-level private --skip-synthesized-members`.
The generated files run `swiftc -emit-symbol-graph` as one module.
`bridge.py` reads the symbol graphs and gives the comments to `docroles`.
It then maps the rows back to the lines and the columns of the source files.
It checks that the text of each line equals the source at that place.
Tersely reads the same folder with `tersely debug roles --isolated`.

The comparison is `common/compare.py` with two excuses, and the report counts the rows of each.

- `body_roles` gives an HTML block no role, which is a known shared defect.
- `DocC` extracts the text of a row and never renders it, and Tersely has no role for dropped text.

`generate.py` writes files of random doc comments from the shapes that swift-markdown and `DocC` tell apart.
The shapes are paragraphs, lists, indented and fenced code, and callouts of every kind of tag.
They also include asides, block quotes, HTML, headings, tables, link definitions, block directives, Doxygen commands and trailing blanks.
Each declaration is a function, or a struct with a function.
The comment has `///` lines in 80 percent of the cases.
In the other cases it is a `/** */` block with art, with no art, or with text on the first line.
A batch of 100 files runs in one container and one process of Tersely.
A batch with a difference stays in the output folder.

```sh
python3 -m differential.swift.run --corpus
python3 -m differential.swift.run --fuzz 10000 --seed 1
```

`corpora.toml` pins the source archives of the corpora by their SHA-256.

## Results

The conditions are x86_64 Linux, podman 5.7.0 and the release build of Tersely with `comrak` 1.2.0 (`release-0.0.5`).
The image holds the Swift snapshot `swift-DEVELOPMENT-SNAPSHOT-2026-12-01-a`, swift-markdown `ea1d88b` and swift-docc `eef84f8`.
The corpus runs take about 30 seconds, and 10,000 generated files take about 110 seconds.

| Input | Rows the same | Different | Excused | Missing |
|---|---|---|---|---|
| swift-argument-parser 1.8.2: 556 doc comments of symbols, 2,617 rows | 2,612 | 0 | 5 | 0 |
| swift-collections 1.3.0: 1,319 doc comments of symbols, 9,763 rows | 9,754 | 0 | 9 | 0 |
| 10,000 generated files, seed 1, 100 batches, 213,595 rows | 202,520 | 1,389 | 9,595 | 91 |

The 14 excused rows of the corpora are text that `DocC` drops.
They come from lines such as `- Parameters includeHidden: ...`.
`TaggedListItemExtractor` reads only the first word, so it takes the item as the outline `Parameters` and drops its text.
The excused rows of the generated files are 4,924 HTML rows and 4,671 dropped rows.

Tersely also gives rows that the oracle does not.
For swift-argument-parser they are 2,419 rows, 121 of them of the format `SwiftDoc`.
For swift-collections they are 9,693 rows, 2,494 of them of the format `SwiftDoc`.
The `SwiftDoc` rows are comments that the oracle cannot see.

- In swift-argument-parser they are 77 rows of tests and 44 rows of sources.
  The 44 rows come from `unavailable` initializers, local functions, and comments between plain `//` lines.
- In swift-collections they are 1,650 rows of the module `SortedCollections`, which `Package.swift` comments out.
  There are about 400 rows of `BasicContainers` and 160 rows of `ContainersPreview` under an inactive `#if COLLECTIONS_UNSTABLE_CONTAINERS_PREVIEW`.
  Other rows lie in `#if false` blocks, in `#if COLLECTIONS_SINGLE_MODULE`, in the tests and in the benchmarks.

## Differences of the generated files

The 1,389 different rows and the 91 missing rows come from these reasons.
The reason of each row comes from the shape of its comment.

A first line that has more indent than the rest causes nearly all the different rows, which is a reader defect.
`LineList::str` of the compiler drops the indent of the first non-empty line from every line, at most as much as the line has.
It does so before `DocC` cuts the common indent.
The reader cuts only the common indent.
So it reads an indented first line as code, and the rows after it differ.
The input `///       call(a)` followed by `/// text` shows it.
The oracle reads `call(a)` as prose, and Tersely reads it as code.
The same holds for `/**    text` when the other lines of the block have less indent.
1,275 of the 1,389 rows lie in comments whose first line has more indent than the rest.
In a sample of the other 114, each row has that shape or one of the two shapes below.

A line that starts with `///*` causes the 91 missing rows, which is a shared-layer defect in the extraction.
Tersely gives no row for the line, and it splits the comment into two blocks.
The input `/// a`, `///* b`, `/// c` shows it.
The compiler reads `///*` as a doc comment line with the text `* b`.

In two shapes Tersely follows the tree of cmark-gfm, and the helper of the oracle gives another row.

- A line `[b]: https://x` that stays text of a paragraph, while another line of the comment defines the label `b`.
  The helper reads the line as a definition, because the paragraph renders the label as a link and no text holds `[b]:`.
- A line `\t> text` after a line of a block quote.
  cmark-gfm reads it as text of the quote with the literal `> text`, because the tab makes four columns of indent.
  The helper reads the `>` as a marker and gives the column after it.

The parse is `comrak`, which follows cmark-gfm.
Four forms of `pulldown-cmark` cause no difference now.
They are an indented line after a table and a link definition at the start of a paragraph that a table ends.
The other two are a second definition of one label and a definition, `---`, and a definition.
