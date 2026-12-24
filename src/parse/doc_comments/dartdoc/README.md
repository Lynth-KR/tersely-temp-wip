# Dartdoc comments in Dart

This reader reads the doc comments of Dart as dartdoc 9.0.11 reads them.
It reads the directives with a grammar of its own, and parses the text with comrak 1.4.0 as CommonMark with the extensions of GFM.
A project names the format with `dart = "dartdoc"` under `[doc-formats]`, and the table of its directives is `[doc-comments.dartdoc]`.
Without that entry, a doc comment of Dart is a plain comment.

## What the reader derives from the source

Dartdoc and the analyzer of Dart are under the BSD-3-Clause license.
The grammar of the reader derives each of its rules from these sources:

- The patterns of the directives in `lib/src/model/documentation_comment.dart` of dartdoc 9.0.11, the order in which `processComment` applies them, and `_stripDocImports`.
- `_parseNodoc`, `_parseDocImport` and `_parseOneCommentReference` in `lib/src/fasta/doc_comment_builder.dart` of analyzer 14.7.0.
- `_parseTypeVariables` in `lib/src/comment_references/parser.dart` of dartdoc 9.0.11, for the type arguments of a name in brackets.
- The parser of an import directive in `_fe_analyzer_shared` 111.0.0, for the range of `@docImport`.

The spec of dartdoc names GitHub Flavored Markdown ([section 2.3]).
The reader parses each comment with comrak 1.4.0, as cmark-gfm parses CommonMark with the tables, strikethrough, autolinks and task lists of GFM.
Where `package:markdown` 7.4.0, which dartdoc uses, parses it differently, the reader follows cmark-gfm.
The parts of Markdown become what the [shared rules](../README.md#markdown) specify.

## Which comments are doc comments

- A comment that starts with `///` or `/**` is a doc comment ([section 2.1], [section 2.2]).
  So `//// text` is one with the text `/ text`, and `/**/` is one with no text.
- Block comments nest, so a `/*` inside a doc comment opens a level that its own `*/` closes ([section 2.2]).
  A `/**` that no `*/` closes is not a comment.
- The spec joins the `///` lines that plain comments and blank lines separate ([section 2.1]).
  The reader reads each run of `///` lines separately, and `split-doc-comment` reports what splits them ([rule](../../../../docs/rules/split-doc-comment.md)).
- The reader reads every doc comment, also one that the spec ignores before an annotation ([section 3.5]) and one before no declaration.

## The text of a comment

The `///` of a line and all the blanks after it are `Dropped`, but inside a fenced code block the blanks remain ([section 2.1]).
In a block comment, the opener and the closer are `Dropped`.
So are a `*` that opens a later line and the blanks around it ([section 2.2]).
A later line without that `*` retains its blanks.

## Directives

A directive is one tag `{@DIRECTIVE ARG=VALUE ...}`, or two tags with content between them ([directives]).
`processComment` of dartdoc 9.0.11 removes the directives before Markdown, so a directive inside a code span or a code block is a directive too.
The text before a directive and the text after it join, so `Cats. {@category Alpha} text` produces `Cats.text`.
A paragraph that contains only directives produces no block.

## What each part becomes

<!-- tersely-off[table]: each row pairs a part of the format with its kind and source. -->
| Part | Becomes | Scope | Source |
|---|---|---|---|
| `{@macro name}`, `{@youtube ...}` and `{@animation ...}` | `Dropped` | | [templates], [youtube], [animation] |
| `{@example path}` on a line of its own | `Dropped` | | [example] |
| `{@category name}` and `{@subCategory name}` | `Dropped` | | [categories] |
| `{@canonicalFor name}` | `Dropped` | | [canonicalFor] |
| The tags of `{@template name}`, `{@endtemplate}`, `{@tool arguments}`, `{@end-tool}`, `{@inject-html}` and `{@end-inject-html}` | `Dropped` | | [templates], [tools], [inject-html] |
| The body of `{@template}` and of `{@tool}` | `Prose` | Inherited | [templates], [tools], [Places of prose](../README.md#places-of-prose), [Markdown](../README.md#markdown) |
| The body of `{@inject-html}` | `Prose` | Inherited | [inject-html], [HTML](../README.md#html) |
| A text in braces that no pattern matches, such as `{@deprecated}` | `Prose` | Inherited | [Places of prose](../README.md#places-of-prose) |
| `@nodoc` at the start of a line outside a fenced code block, before a space or the end of the line | `Dropped` | | [nodoc] |
| `@docImport` at the start of a line outside a fenced code block, with the import directive after it | `Dropped` | | [section 5.2] |
| The text after that import directive | `Prose` | Inherited | [Places of prose](../README.md#places-of-prose) |
| A name in brackets with no definition, of the form that `_parseOneCommentReference` accepts, also with type arguments such as `[List<int>]` | `Masked` | | [section 2.4], `_parseTypeVariables` for the type arguments |

<!-- tersely-on -->

A comment of more than 100 levels produces no block, as the [shared rules](../README.md#nesting) specify.

## Patches

The reader adds these to the shared layer of Markdown:

- The text that `comrak` reads contains no directive that a pattern of `DIRECTIVES` matches, and no `@nodoc` and `@docImport` that `text_of` drops ([Directives](#directives)).
- A name in brackets with no definition is a reference, by `names::is_reference` as the `names` of `MARKDOWN` (the table above).
- A directive of `code-tags` is one placeholder in the text that `comrak` reads.
  `fill_placeholders` returns the bytes of the directive as `Masked` ([Settings of a project](#settings-of-a-project)).

## Quirks

- The margin of a line is the margin of the spec ([section 2.1], [section 2.2]).
  `stripCommentDelimiters` in `lib/src/utils.dart` of dartdoc 9.0.11 removes another margin.
- The form `[:code:]` is `Prose` as written, because the documentation names no such form.
  `_InlineCodeSyntax` of dartdoc 9.0.11 reads it as code.
- Dartdoc 9.0.11 reads an alert such as `> [!NOTE]`, so its marker is `Dropped`, although GFM has no alert.
- The spec names a footnote such as `[^1]`, but GFM has none, so a footnote is `Prose` as written.
  No Dart comment of the corpus contains one.
- Math such as `$x$` is `Prose` as written, because GFM has none.
- `[operator []]` and `[[]]` are names of `_parseOneCommentReference`, but cmark-gfm parses no link there, so they are `Prose` as written.

## Settings of a project

- `dart = "dartdoc"` under `[doc-formats]` enables the format for the files of Dart.
- `[doc-comments.dartdoc]` names the directives that the project adds, such as the `note` of `{@note text}`.
  - `prose-tags` names a directive whose arguments are prose.
    The reader parses these arguments as part of the Markdown around them.
  - `code-tags` names a directive that is a word of code in a sentence.
  - `ignore-tags` names a directive that is not prose.
- The name of a directive has no `{@`, no `}`, no `@` and no blank.
  The case of the name counts.
  These names of dartdoc are errors of the configuration: `macro`, `youtube`, `animation`, `example`, `category`, `subCategory`, `canonicalFor`, `template`, `endtemplate`, `tool`, `end-tool`, `inject-html`, `end-inject-html`, `nodoc` and `docImport`.
- [Tags of a project](../../../../docs/formats/index.md#tags-of-a-project) describes a name in two lists, and a label such as `Takes:`.
- Write code in a code span or in a fence.
  An indent marks no code, because dartdoc removes the blanks at the start of a line.
  A name in brackets, such as `[Foo.bar]`, is code too.

[section 2.1]: https://github.com/dart-lang/dartdoc/blob/84b49067b2c9c21a62d431d6e42e4fd340d3c32d/doc/dart_documentation_comment_specification.md#21-line-based-doc-comments-recommended-standard
[section 2.2]: https://github.com/dart-lang/dartdoc/blob/84b49067b2c9c21a62d431d6e42e4fd340d3c32d/doc/dart_documentation_comment_specification.md#22-block-based-doc-comments-historic-not-recommended
[section 2.3]: https://github.com/dart-lang/dartdoc/blob/84b49067b2c9c21a62d431d6e42e4fd340d3c32d/doc/dart_documentation_comment_specification.md#23-content-format-markdown
[section 2.4]: https://github.com/dart-lang/dartdoc/blob/84b49067b2c9c21a62d431d6e42e4fd340d3c32d/doc/dart_documentation_comment_specification.md#24-references
[section 3.5]: https://github.com/dart-lang/dartdoc/blob/84b49067b2c9c21a62d431d6e42e4fd340d3c32d/doc/dart_documentation_comment_specification.md#35-invalid-placements
[section 5.2]: https://github.com/dart-lang/dartdoc/blob/84b49067b2c9c21a62d431d6e42e4fd340d3c32d/doc/dart_documentation_comment_specification.md#52-scope-precedence-hierarchy
[directives]: https://github.com/dart-lang/dartdoc/blob/v9.0.11/doc/directives.md
[youtube]: https://github.com/dart-lang/dartdoc/blob/v9.0.11/doc/directives.md#youtube---youtube-videos
[animation]: https://github.com/dart-lang/dartdoc/blob/v9.0.11/doc/directives.md#animation---animations
[example]: https://github.com/dart-lang/dartdoc/blob/v9.0.11/doc/directives.md#example
[categories]: https://github.com/dart-lang/dartdoc/blob/v9.0.11/doc/directives.md#category-and-subcategory---categories
[canonicalFor]: https://github.com/dart-lang/dartdoc/blob/v9.0.11/doc/directives.md#canonicalfor---canonicalization
[templates]: https://github.com/dart-lang/dartdoc/blob/v9.0.11/doc/directives.md#template-and-macro---templates-and-macros
[tools]: https://github.com/dart-lang/dartdoc/blob/v9.0.11/doc/directives.md#tool---external-tools
[inject-html]: https://github.com/dart-lang/dartdoc/blob/v9.0.11/doc/directives.md#inject-html---injected-html
[nodoc]: https://github.com/dart-lang/dartdoc/blob/v9.0.11/doc/directives.md#nodoc---do-not-include-documentation
