# Settings of the prose

These settings determine which text is prose, and which text no rule of prose reads.
[How Tersely reads prose](../concepts/prose.md) describes what Tersely reads without them.

To exclude a text from the rules, choose the setting by the kind of the text:

- A whole comment or a whole line that is not prose: [`block-ignores`](#block-ignores)
- A word or a part of a line that is not prose: [`token-ignores`](#token-ignores)
- The text after a tag of a plain comment, or after a label of a document: [`line-tags`](#line-tags)
- The text after a tag of a doc comment: [`doc-comments`](#doc-comments)

## `doc-formats`

This setting names the doc format of each language, such as Doxygen for C++.
Tersely then reads the doc comments of the language by that format.

The value is a table from a language identifier of VS Code to a format, and the default is an empty table.
A format is the name of a built-in format, `"none"`, or a table of [custom markers](../formats/index.md#custom-doc-comment-markers).
[Doc comment formats](../formats/index.md) lists the built-in formats of each language.
Each language with comments in [Files that Tersely reads](../reference/files.md) accepts `"none"` and custom markers.

```toml
[doc-formats]
cpp = "doxygen"
python = "google"
go = "none"
shellscript = { markers = ["##"] }
```

Without an entry, Tersely reads the doc comments of the language as plain comments, and it does not read the docstrings of Python.
`--fix` then changes no file of the language.

### Languages with more than one identifier

- As in VS Code, `javascriptreact` is the language of `.jsx` files, and `typescriptreact` is the language of `.tsx` files.
- A Svelte component uses `javascript` or `typescript` for its script, `css` or `scss` for its style, and `svelte` for its markup.
- A project with `objective-c` must also set `objective-cpp`, because `FTheader` and `CheckObjCOrCpp` of Vim assign Objective-C headers to `objcpp`.

## `doc-comments`

This setting adds the tags of the project to a doc format.

The value contains one table for each doc format, and by default a project adds no tag.
Each table accepts the lists `prose-tags` and `ignore-tags`, and the tables of most formats also accept `code-tags`.
[Tags of a project](../formats/index.md#tags-of-a-project) describes the tables and their lists.

```toml
[doc-comments.doxygen]
prose-tags = ["thread_safety"]
code-tags = ["true", "false"]
ignore-tags = ["library"]

[doc-comments.docstring]
prose-tags = ["Takes:"]
```

## `rst`

This setting is a table for the reader of reStructuredText, and `default-role` is its only key.
`default-role` is the role of the text in one pair of backquotes with no role.
Tersely reads no `conf.py`, so write the `default_role` of a Sphinx project here.

The value of `default-role` is the name of a role, and it has no default.

```toml
[rst]
default-role = "py:obj"
```

The text has the kind of the text of that role:

- `code` produces code, and `emphasis` produces words.
- A role that creates a reference, such as `autolink` or `py:obj`, follows the rule of that role.
- A role that Tersely does not know, such as one of an extension of Sphinx, produces code.
  An explicit role that Tersely does not know produces code too.

The key applies to `.rst` files and to the docstrings of the styles `google`, `numpy` and `sphinx`.
It replaces the default of the style.

## `line-tags`

This setting lists the tags whose text names code or structure, such as `Guide: guide/model.md`.
No rule of prose reads such a line, but `line-length`, `marker-space` and `cpp-line-comment` still apply to it.
If the text after a tag is prose, add the tag to [`paragraph-tags`](#paragraph-tags) instead.

The value is a list of tags, and the default is an empty list.

```toml
line-tags = ["Guide:", "@hidden"]
```

### The form of a tag

A tag of `line-tags` or of `paragraph-tags` has one of two forms:

- A name, such as `@contract`.
  The list can omit the `@` or the `\`, but the comment must contain one of them.
- A label that ends with a colon, such as `Returns:`.
  It starts the text of a line, and it matches only in its own case.

### Where Tersely reads the tags

Plain comments read the names and the labels of `line-tags` and `paragraph-tags`.
Markdown files and reStructuredText files read only the labels, so `@contract` is text there.
A language without a format in [`doc-formats`](#doc-formats) has only plain comments.
A doc comment of a format reads the tags of its table in [`doc-comments`](#doc-comments) instead.

The default labels, such as `TODO:`, apply to every comment.
In a Go file, the marker of a note is a default label too, as `go/doc` reads it.
An example is `BUG(who)` with or without the colon.

## `paragraph-tags`

This setting lists the tags whose text is prose, such as `cause: The set has no such column.`.
The prose can span several lines.
So `sentence` asks for a stop at its end, and `fragment` does not count the label as a phrase before a colon.

The value is a list of tags, and the default is an empty list.
[The form of a tag](#the-form-of-a-tag) applies here too.

```toml
paragraph-tags = ["@contract", "Returns:"]
```

### Skip the argument of a tag

A tag of the project can accept an argument, such as the name in `/// @contract max_digits: The value is from 0 to 9.`.
Tersely does not know which tags accept one, so it reads the argument as prose.
`fragment` treats a name before a colon as a label, and reports it.
Name the argument and its colon in `token-ignores`:

```toml
paragraph-tags = ["@contract"]
token-ignores = [
  # The name after `@contract`, with its colon.
  '(?<=@contract )\w+:?',
]
```

## `block-ignores`

This setting lists regular expressions for whole comments and whole lines that are not prose, such as a license notice.
No rule of prose reads the text of a match, but [three other rules](#the-effect-of-a-match) can still report it.

The value is a list of [regular expressions](#the-syntax-of-an-expression), and the default is an empty list.

```toml
block-ignores = ['\A[ \t]*globals\b[^\n]*']
```

This expression skips the `/* globals */` comments of JSHint.
Tersely already recognizes the directives of official toolchains and of widely used linters, formatters and type checkers.
If a tag precedes a sentence, name the tag in [`paragraph-tags`](#paragraph-tags) or in the `prose-tags` of its doc format instead.

### The text that an expression matches

In a Markdown or reStructuredText file, Tersely matches each expression against the whole file.

In a code file, Tersely matches each expression against the text of each comment block.
A comment block is the comment lines that follow each other, joined with newlines.
A comment after code on its line is a block of its own.
The text of a line is what remains after the marker, the opener and the closer.
A later line of a block comment of C also loses the blanks and the star at its margin.

### The syntax of an expression

The expressions use the syntax of the Rust crate `regex` with no flags.
The crate `fancy-regex` reads an expression with a lookaround or a backreference.
Write `(?s)` at the start of an expression so that `.` matches a newline.
Single quotation marks form a TOML literal string, so the backslashes need no escape.

### Skip a license notice

In comments, Tersely skips the lines that contain `SPDX-License-Identifier:`, `SPDX-FileCopyrightText:`, `REUSE-IgnoreStart` or `REUSE-IgnoreEnd`.
It checks the other lines of a license notice, such as the text of the MIT license.
Name the notice in `block-ignores`, and a copyright line in `token-ignores`:

```toml
block-ignores = [
  # The MIT license, from its title to its last line.
  '(?s)MIT\s+License.*?DEALINGS\s+IN\s+THE\s+SOFTWARE\.',
  # The Apache License 2.0, from its first line to its last line.
  '(?s)Licensed\s+under\s+the\s+Apache\s+License.*?limitations\s+under\s+the\s+License\.',
]
token-ignores = [
  # A copyright line, such as `Copyright (c) 2026 Name` or `Copyright 2026 Name`.
  'Copyright (\(c\) )?\d{4}.*',
]
```

The expressions match the text of the comment without its delimiters, such as `#` or `//`.
Each `\s+` matches a blank or a line break, so the expressions match whatever line breaks the notice has.

## `token-ignores`

This setting lists regular expressions for a part of a line that is not prose, such as the name of a product.
The rules read a match as they read a code span, so the words around it retain their place in the sentence.
[Three other rules](#the-effect-of-a-match) can still report the text of a match.

The value is a list of [regular expressions](#the-syntax-of-an-expression), and the default is an empty list.
Tersely matches each expression within one line of the text of a comment, or within one line of a document.

```toml
token-ignores = ['\b(?:ClangFormat|EditorConfig)\b']
```

[Skip the argument of a tag](#skip-the-argument-of-a-tag) shows an expression for the argument of a tag.

If only blanks follow a match on its line, Tersely skips the match as it skips a match of `block-ignores`.
An example is a match of a whole copyright line.

## The effect of a match

The text of a match of `block-ignores` or `token-ignores` can still cause findings of three rules:

- `line-length` counts the columns of the text.
- `cpp-line-comment` reports a `/* */` comment that contains the text.
- `marker-space` reports a match of `token-ignores` right after the marker of a comment.
  Use `block-ignores` for a directive that its tool reads only without a blank there.

The positions of the other findings stay the same.
In a Markdown file, the text after a match at the start of a line does not become indented code.
A message shows the text of the file, also where a match is in it.
A fix does not change the text of a match.
