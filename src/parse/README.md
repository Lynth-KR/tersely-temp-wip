# The parse layer of Tersely

The parse layer reads a file once and produces the parsed data that the rules read.
No rule parses the source again.
The fix of `empty-comment` parses the file again, because a check does not retain its parsed data.

The parse layer selects the places of prose of a file, the text that is prose beyond doubt.
Inside each place of prose, it applies the grammar that its reader follows.
That grammar is the current spec of the format, or the official parser when that parser is the spec.

## Three domains and the syntax boundary

A plain comment, a doc comment and a document are three separate domains.
Heuristics that classify the shape of a plain comment never apply to a doc comment or a document.

For source code, two boundaries stay separate:

- Extraction computes each line's physical comment-syntax range (`Line::uncommented`) from the language delimiters and any active doc marker.
  `ignores`, plain comments and the rules of layout share that range.
- Each doc comment reader parses the comment text according to its own doc tool rules and emits `ReaderOutput`.
  Rules that inspect prose content, including `comment-annotation`, read the reader output and the comment layer rather than raw source lines.

## Pipeline order

```mermaid
flowchart TD
    file["file"]
    doc_reader["document reader (one per format)"]
    extract["extract: find comments, assign CommentForm, mark Plain or Doc"]
    ignores["ignores: mask block-ignores and token-ignores"]
    plain_reader["plain comment reader (asks judge about ambiguous lines)"]
    doc_comment_reader["doc comment reader (one per active language format)"]
    ir["ReaderOutput (intermediate representation)"]
    comment_layer["comment layer: licenses, directives, tags and comment annotations"]
    units["units(): ReaderOutput -> ProseMap"]
    parsed["Parsed"]

    file -->|"document (.md, .rst, ...) or commit message"| doc_reader --> ir
    file -->|"source code"| extract --> ignores
    ignores -->|Plain| plain_reader --> ir
    ignores -->|Doc| doc_comment_reader --> ir
    ir -->|documents| units
    ir -->|comments| comment_layer --> units
    units --> parsed
```

A language reads doc comments with a doc reader only when `[doc-formats]` selects a format for that language.
Without a declared format, or with `"none"`, all comments of that language route to the plain comment reader.

A reader drops only syntax, code marks and exact directives that are not prose beyond doubt.
Ambiguous lines of a plain comment (tables, banners, decorations, code and code labels) reach `judge` before GFM runs.
`aligned`, `banner` and `code-like-comment` report the judged anti-pattern shapes.

## Layers

Each module of this folder has a layer in `PARSE_LAYERS` of `tests/architecture.rs`.
Each module of this folder uses only the modules of lower layers.
Two consequences are not obvious from the code:

- Extraction is below the doc formats, so it does not read `[doc-formats]`.
  Its caller passes the doc syntax of each language in `DocSyntaxByLanguage`.
- `parse.rs` is above every module of this folder, so no module here uses a name through `parse.rs`, except in its tests.

## Reader documentation

Each doc comment reader has a `README.md` beside its code.
Each document reader has a `prose.md`.
Each such page names the places of prose of the format, cites the upstream spec or parser, and states what each part becomes in `ReaderOutput`.
The shared rules for all doc comment readers appear in `doc_comments/README.md`.
Field-level contracts appear on the Rust types in `parsed.rs`, `extract.rs`, `comment_layer.rs` and `ir/`.
