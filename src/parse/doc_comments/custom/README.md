# Custom doc comments

This reader reads doc comments marked by project-configured custom markers under `[doc-formats]`.
No external documentation tool defines their grammar, so the reader parses their text as GitHub Flavored Markdown (GFM) with `comrak`.
A project configures custom markers for any comment-supporting language by setting `{ markers = [...] }` under `[doc-formats]`.

## What the reader derives from the source

This reader ports no third-party code.
It reuses the shared GFM reader (`src/parse/markdown/gfm.rs`), which also checks the nesting.

## Which comments are doc comments

- A comment whose text opens with one of the configured `markers` is a doc comment wherever it occurs.
  Each marker must extend a supported comment opener of its language by at least one character and contain no whitespace or control character.
- When several configured markers match the start of a comment, the longest marker wins.
- A marker of one repeated ASCII character (such as `///` or `###`) skips longer runs of that character (such as `////` or `####`).
  Those banner frames stay plain comments unless the longer marker is listed too.
- When `/**` is configured for a C-style block comment, `/**/` and `/***` stay plain comments.
  `/***` matches when listed explicitly, and `/**/` is rejected because it contains `*/`.
- Consecutive line comments join only when their openers match, and a line comment after code does not join lines below it.
- Custom markers replace built-in doc formats for that language.
  Python string docstrings and position-based doc comments (Go, YARD, PowerShell help, and Sphinx `#:`) are then inactive.
- Unsupported forms fail configuration loading: PHP `#[` (attribute syntax), Ruby `=begin`, and Lua `--[=[` or CMake `#[=[` brackets with `=` signs.

## The text of a comment

- Extraction strips the configured marker from each line of a line doc comment.
- Extraction strips the opener from the first line of a block comment and the closer from its last line.
  Later lines of a C-style block comment also lose leading blanks and a `*` margin when a `*` margin is present.
- For a line comment run, the reader removes the minimum leading ASCII space count shared by all non-blank lines.
- For a single-line block comment, the reader trims leading and trailing whitespace.
- For a multi-line block comment, the reader trims leading whitespace on the first line (dropping it if blank).
  On later lines, it removes the minimum leading ASCII space count shared by all non-blank lines.
- On line runs and later lines of a multi-line block comment, leading tabs stay untouched so GFM reads them as indented code blocks.
- Each byte stripped by extraction or dedenting is `Dropped`.

## What each part becomes

The reader delegates the dedented text directly to the shared GFM reader (`gfm::blocks`).

<!-- tersely-off[table]: each row pairs a Markdown part with its kind and scope. -->
| Part | Becomes | Scope | Source |
|---|---|---|---|
| A paragraph | `Prose` | `Paragraph` | `gfm::blocks` |
| The text of a heading | `Prose` | `Heading(level)` | `gfm::blocks` |
| The text of a list item | `Prose` | `ListItem` | `gfm::blocks` |
| The text of a block quote | `Prose` | `BlockQuote` | `gfm::blocks` |
| The text of a link | `Prose` | Inherited | `gfm::blocks` |
| The alt text of an image | `Prose` | `AltText` | `gfm::blocks` |
| The text inside emphasis or strikethrough | `Prose` | Inherited | `gfm::blocks` |
| A code span, autolink target, or inline math | `Masked` | | `gfm::blocks` |
| A line end of a block | `Break(Soft)` | | `gfm::blocks` |
| A hard line break | `Break(Hard)` | | `gfm::blocks` |
| Markdown block and inline punctuation marks | `Dropped` | | `gfm::blocks` |
| A fenced or indented code block, table, or HTML script/style block | No block | | `gfm::blocks` |

<!-- tersely-on -->

A comment of more than 100 levels produces no block, and Tersely reports `nesting-depth`.
See the [shared rules](../README.md#nesting).

## Patches

None.
The reader passes the dedented text directly to `gfm::blocks`.

## Quirks

None.

## Settings of a project

- `[doc-formats.<language>]` accepts `markers` (required non-empty array of strings) and optional `prose-tags` and `ignore-tags` arrays.
- `prose-tags` and `ignore-tags` accept a tag name (such as `@contract` or `errors`) or a label ending with a colon (such as `Takes:`).
  The comment layer applies them to that language's doc comments.
- HTML comment directives (`<!-- tersely-... -->`) work inside custom doc comments in addition to plain comment directives.
- `[doc-comments]` has no `custom` section.
  Per-language project tags live inside `[doc-formats.<language>]`.
