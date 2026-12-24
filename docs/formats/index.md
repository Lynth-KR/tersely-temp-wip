# Doc comment formats

Tersely reads a doc comment by the format of its doc tool, which decides what is prose, markup and code.
Name the format of each language under `[doc-formats]`:

```toml
[doc-formats]
cpp = "doxygen"
python = "google"
go = "none"
```

Tersely does not guess the format, so Rust and Go need an entry too.

If a language with a built-in format has no entry, the check prints a note that names the language, and these things change:

- Tersely reads the doc comments as plain comments, so the markup of the format can cause wrong findings.
- It reads no docstring of Python.
- `--fix` changes no file of the language.

## The formats

The page of each format describes which text is prose, how to mark code, and which tags a project can add.

<!-- tersely-off[table]: each row contains one value in each column for reference. -->
| Format | Setting in `[doc-formats]` | Comments |
|---|---|---|
| [Doxygen](../../src/parse/doc_comments/doxygen/README.md) | `c = "doxygen"`, `cpp = "doxygen"` | `///`, `//!`, `/** */`, `/*! */` |
| [Javadoc](../../src/parse/doc_comments/javadoc/README.md) | `java = "javadoc"` | `/** */`, `///` |
| [C# XML documentation](../../src/parse/doc_comments/xmldoc/README.md) | `csharp = "xmldoc"` | `///`, `/** */` |
| [Swift markup](../../src/parse/doc_comments/docc/README.md) | `swift = "docc"` | `///`, `/** */` |
| [DocC](../../src/parse/doc_comments/docc/README.md) | `objective-c = "docc"`, `objective-cpp = "docc"` | `///`, `//!`, `/** */`, `/*! */` |
| [JSDoc](../../src/parse/doc_comments/jsdoc/README.md) | `javascript = "jsdoc"`, `javascriptreact = "jsdoc"` | `/** */` |
| [TypeDoc](../../src/parse/doc_comments/typedoc/README.md) | `typescript = "typedoc"`, `typescriptreact = "typedoc"` | `/** */` |
| [KDoc](../../src/parse/doc_comments/kdoc/README.md) | `kotlin = "kdoc"` | `/** */` |
| [dartdoc](../../src/parse/doc_comments/dartdoc/README.md) | `dart = "dartdoc"` | `///`, `/** */` |
| [LuaCATS](../../src/parse/doc_comments/luacats/README.md) | `lua = "luacats"` | `---` |
| [`PHPDoc`](../../src/parse/doc_comments/phpdoc/README.md) | `php = "phpdoc"` | `/** */` |
| [Scaladoc](../../src/parse/doc_comments/scaladoc/README.md), with Markdown | `scala = "scaladoc"` | `/** */` |
| [YARD](../../src/parse/doc_comments/yard/README.md), with Markdown | `ruby = "yard"` | `#`, `=begin` |
| [Docstrings](../../src/parse/doc_comments/docstring/README.md) that Sphinx reads | `python = "google"`, `"numpy"` or `"sphinx"` | Docstrings, `#:` |
| [Docstrings](../../src/parse/doc_comments/docstring/README.md) that mkdocstrings reads, with Markdown | `python = "mkdocstrings-google"`, `"mkdocstrings-numpy"` or `"mkdocstrings-sphinx"` | Docstrings |
| [rustdoc](../../src/parse/doc_comments/rustdoc/README.md) | `rust = "rustdoc"` | `///`, `//!`, `/** */`, `/*! */` |
| [Go doc comments](../../src/parse/doc_comments/godoc/README.md) | `go = "godoc"` | `//` or `/* */` right before a top-level declaration or a package clause |
| [Doc comments of Zig](../../src/parse/doc_comments/zigdoc/README.md) | `zig = "zigdoc"` | `///`, `//!` |
| [Comment-based help of PowerShell](../../src/parse/doc_comments/pshelp/README.md) | `powershell = "pshelp"` | `<# #>`, `#` |

<!-- tersely-on -->

If no doc tool reads the comments of a language, or if Tersely does not support the doc tool, write `"none"`, or name [custom markers](#custom-doc-comment-markers).

## Tags of a project

A table under `[doc-comments]` names the tags that a project adds to a format:

```toml
[doc-comments.doxygen]
prose-tags = ["thread_safety"]
code-tags = ["true", "false"]
ignore-tags = ["library"]
```

- `prose-tags` names the tags whose content is prose.
  The content of an unknown tag is prose too, and some formats, such as Doxygen and LuaCATS, also read its name as prose.
- `code-tags` names the tags whose content is code.
- `ignore-tags` names the tags whose content is not prose.

The table has the name of the format, such as `[doc-comments.kdoc]`, and the table for Python is `[doc-comments.docstring]`.
`docstring`, `rustdoc`, `godoc`, `zigdoc` and `pshelp` accept no `code-tags`, and a name there matches `@name` or `\name` at the start of a line.

`prose-tags` and `ignore-tags` also accept a label that ends with a colon, such as `Takes:`, which matches at the start of a line.

A tag that the format reads itself, such as `param` of JSDoc, is an error of the configuration.
With `python = "google"` or `"mkdocstrings-google"`, so is a label of a section, such as `Returns:`.

If a name is in two lists, `prose-tags` has precedence over `code-tags`, and `code-tags` over `ignore-tags`.
For a label, and for a name in the five tables without `code-tags`, `ignore-tags` has precedence over `prose-tags`.

## Custom doc comment markers

If a project marks its doc comments in a way of its own, name the markers in place of a format:

```toml
[doc-formats]
shellscript = { markers = ["##", "#:"], prose-tags = ["@param", "Returns:"], ignore-tags = ["Guide:"] }
cpp = { markers = ["//:", "/*:"] }
```

Tersely reads the text of these comments as GitHub Flavored Markdown.
The markers replace the built-in format of the language, so Tersely then reads no docstring in Python.

Each marker starts with a comment opener of the language and adds at least one character, such as `##` for `#`.
A marker of one repeated character, such as `///`, does not match a longer run, such as `////`, unless the list contains that run too.

The [page of custom markers](../../src/parse/doc_comments/custom/README.md) describes the other limits.
