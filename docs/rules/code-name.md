<!-- `UPDATE_GENERATED=1 cargo test --lib rules::page` writes this page from the code of the rule. Do not edit it. -->

# `code-name`

A name of code without the mark that its format has for code.

The default severity is `suggestion`.
The rule checks comments, documents and commit messages.
The rule has no fix.

## What it reports

The rule reports a name of code without the mark that its format has for code.

These forms are names of code:

- A word that contains `_`, such as `load_glyph`
- A word with a capital after a small letter, such as `setState`
- A path with `::`, such as `std::vector`
- A call, such as `run()`

These texts are no findings:

- A word without `_` that starts with two capitals, such as `XMLHttpRequest`
- The names in the default `doc-valid-idents` of clippy, such as `GitHub`, `macOS` and `NaN`, and other names of products
- A name in text where its format reads no mark, such as front matter, the help of PowerShell or the summary of a PHPDoc comment
- In a Go doc comment, an unexported name, and the name of the declaration at the start of the comment

An exception exempts only itself, so the rule reports `load_glyph` in `FreeType::load_glyph`.

## Why

With the mark, a reader distinguishes a name of code from a word, and the other rules read the name as code.

## Examples

The rule reports this text:

```text
Call ordered_neighbour first.
Pass neighbourCount to the solver.
Read std::vector and run() here.
Skip _private in the list.
Pass fontTools의 option.
Call FreeType::load_glyph here.
```

The rule does not report this text:

```text
Call `ordered_neighbour` first.
Push the code to GitHub and PyPI.
Read https://example.com/a_b first.
Use Python 3.11 on macOS.
A value of NaN marks a bound that is not set, and the run takes 2 GiB, 64 KiB or 4 MiB.
Build it for x86_64 with MinGW, and read the CommonMark spec.
Use FreeType에서 the glyph.
Open FreeType::Face and GitHub::api here.
```

## Resolve a finding

Mark the name as its format does:

- Backticks in Markdown and in a plain comment
- `{@code ...}` in Javadoc
- `<c>...</c>` in the XML documentation of C#
- Double backticks in reStructuredText
- `<code>...</code>` in an HTML block
- A doc link, such as `[Reader]`, in a Go doc comment

If the name is the name of a product, add it to `token-ignores`.
