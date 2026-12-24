# Rustdoc comments in Rust

This reader reads only the places where the rustdoc book asks for prose, and nothing else of a comment.
rustdoc 1.99.1 parses Markdown with `pulldown-cmark` 0.11.3 and the options of `main_body_opts` (`compiler/rustc_resolve/src/rustdoc.rs`).
The reader runs that version with those options except smart punctuation, so quotation marks and dashes remain as written ([Rendering](../README.md#rendering)).
It finds the comments with the tokens of `rustc_lexer` 1.99.1.
A project names the format with `rust = "rustdoc"` under `[doc-formats]`.
The parts of Markdown become what the [shared rules](../README.md#markdown) specify, and the sections below state what rustdoc changes.

## What the reader derives from the source

Rust is under the MIT license or the Apache-2.0 license.
`rustdoc/links.rs` ports `preprocess_link`, `should_ignore_link` and `Disambiguator::from_str` (`src/librustdoc/passes/collect_intra_doc_links.rs`) and `strip_generics_from_path` (`compiler/rustc_resolve/src/rustdoc.rs`) of rustdoc 1.99.1.
The text of a comment follows the functions of rustdoc 1.99.1 that the next sections name.

## Which comments are doc comments

- `///` and `/**` document the item after the comment, and `//!` and `/*!` document the item that contains it ([comments][comments: doc-comments]).
- `////`, `/***` and `/**/` start a plain comment ([comments][comments: r-comments.doc.syntax]).
- The opener of a doc comment after code on its line starts a doc comment too.
  `line_comment` and `block_comment` of `rustc_lexer` in rustdoc 1.99.1 determine that, whatever precedes the opener (`compiler/rustc_lexer/src/lib.rs`).
  The `///` lines that follow one another are one comment.
  A `///` after code is the first line of its comment, so it does not join the line above it.
- A block comment that nothing closes runs to the end of the file (`block_comment` of `rustc_lexer` in rustdoc 1.99.1 returns `terminated: false`, `compiler/rustc_lexer/src/lib.rs`).
- `#[doc = "..."]` is a string of an attribute and not a comment, so the reader extracts no text from it ([the doc attribute]).
  The settings of `#[doc(...)]` contain no comment either.

## The text of a comment

Rustdoc reads all the doc comments of an item as one text, and the reader reads one doc comment at a time.
The text of a doc comment follows these functions of rustdoc 1.99.1:

- `rustc_lexer` and `rustc_parse::lexer` (`compiler/rustc_lexer/src/lib.rs`, `compiler/rustc_parse/src/lexer/mod.rs`)
- `beautify_doc_string` (`compiler/rustc_ast/src/util/comments.rs`)
- `unindent_doc_fragments` and `add_doc_fragment` (`compiler/rustc_resolve/src/rustdoc.rs`), for the lines of one doc comment

The comment syntax and the bytes that these functions remove belong to no run of a block.

The doc comments before an item are attributes in the attribute list of that item.
A plain comment, a blank line or another attribute can be between them.
Each run of doc comments that nothing splits is a separate text.
A plain comment, a blank line or an attribute between two runs of one style in the same attribute list splits them.
The reader reads that plain comment as a plain comment.
The split is a finding of `split-doc-comment`.
Doc comments that touch, such as `///` and a `/** */` on the next line, are two texts and not a split.
A token of code, such as the `{` of the body of an item, ends an attribute list.
So the `//!` and `/*! */` comments at the top of the file and those right after such a `{` form lists of their own.
A `doc` attribute can have a value, also inside `#[cfg_attr(..., doc = ...)]`.
rustdoc joins the value of `#[doc = ...]` to the outer doc comments of the list, and the value of `#![doc = ...]` to the inner ones.
The reader reads the doc comments before the first value of their style, and none after it ([Quirks](#quirks)).

## What each part becomes

Rustdoc reads CommonMark with strikethrough, footnotes, tables and task lists ([markdown]).
Rustdoc links an item from its path in brackets ([valid links]), so the [shared rules](../README.md#markdown) of a name in brackets apply.
A name is a text in brackets with no definition that is a candidate of `preprocess_link` in rustdoc 1.99.1 (`is_link` in `rustdoc/links.rs`).
The book describes the paths in [valid links] and [disambiguators].
A candidate is `Masked` also when no item has that path, such as `[sic]` ([Rendering](../README.md#rendering)).
A text that is not a candidate, such as `[the docs]`, is `Prose` with its brackets.

A blank line after the opening tag of an HTML block such as `<div class="warning">` ends the block ([warning block]).
The Markdown after that blank line is outside the block.
The summary of an item, which runs to the first empty line, is a paragraph like the others.
`# Title {#id}` has no attribute, so the `{#id}` is `Prose`.

A comment of more than 100 levels produces no block, as the [shared rules](../README.md#nesting) specify.

## Patches

- The reader parses with `pulldown-cmark` 0.11.3, and not with `comrak`.
  `rustdoc/markdown.rs` converts the events of that parser into blocks.

## Quirks

- rustdoc 1.99.1 reads the value of a `doc` attribute, such as `#[doc = "..."]` or `#![doc = include_str!("README.md")]`.
  The reader reads no such value.
  The value can be a macro, and Tersely expands no macro.
  Unless the project excludes an included Markdown file, Tersely checks it as a file of its own.
  A value limits what the reader reads in the doc comments of its style in the same attribute list:
  - The reader reads the doc comments before the first value.
  - If no blank line ends the paragraph right before the first value, the value can continue that paragraph.
    The reader reads such a paragraph only if it ends with `.`, `!` or `?`.
  - A value can define a footnote or a link that a doc comment before it refers to.
    The reader reads such a reference as one without a definition, so `[^1]` is `Prose` and `[Name]` is `Masked`.
  - The reader reads no doc comment after a value, because the value can open a code block and not close it.
    `split-doc-comment` reports no split there either.

Where the book and the source of rustdoc 1.99.1 disagree, the reader follows the book ([Places of prose](../README.md#places-of-prose)):

- A path that contains `/`, `[` or `]` is not a candidate, counted after the disambiguator and before the generic arguments ([warnings]).
- `static@` is an unknown prefix, because the book lists no prefix `static` ([disambiguators]).
- The reader removes one pair of backticks around the whole text ([linking to items by name]).
  A text that contains a backtick after that is not a path.

## Settings of a project

- `rust = "rustdoc"` under `[doc-formats]` enables the format for the files of Rust.
- `[doc-comments.rustdoc]` accepts `prose-tags` and `ignore-tags`.
  [Tags of a project](../../../../docs/formats/index.md#tags-of-a-project) states what a name and a label match.
- Write code in a code span, in a fence, or in an indented block.
- No rule reads the string of a `#[doc = "..."]` attribute.

[comments: doc-comments]: https://doc.rust-lang.org/reference/comments.html#doc-comments
[comments: r-comments.doc.syntax]: https://doc.rust-lang.org/reference/comments.html#r-comments.doc.syntax
[the doc attribute]: https://doc.rust-lang.org/rustdoc/write-documentation/the-doc-attribute.html
[markdown]: https://doc.rust-lang.org/rustdoc/how-to-write-documentation.html#markdown
[valid links]: https://doc.rust-lang.org/rustdoc/write-documentation/linking-to-items-by-name.html#valid-links
[warning block]: https://doc.rust-lang.org/rustdoc/how-to-write-documentation.html#adding-a-warning-block
[disambiguators]: https://doc.rust-lang.org/rustdoc/write-documentation/linking-to-items-by-name.html#namespaces-and-disambiguators
[warnings]: https://doc.rust-lang.org/rustdoc/write-documentation/linking-to-items-by-name.html#warnings-re-exports-and-scoping
[linking to items by name]: https://doc.rust-lang.org/rustdoc/write-documentation/linking-to-items-by-name.html
