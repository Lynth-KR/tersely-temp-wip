<!-- `UPDATE_GENERATED=1 cargo test --lib rules::page` writes this page from the code of the rule. Do not edit it. -->

# `markdown-dialect`

Markup of a dialect in the prose of Markdown, such as a role of reStructuredText or an admonition.

The default severity is `error`.
The rule checks comments and documents.
The rule has no fix.

## What it reports

The rule reports markup in the prose of Markdown that neither CommonMark nor GFM reads, such as these:

- A role of reStructuredText right before or after a code span, such as `:func:`
- A line that opens a block of an extension of Python-Markdown, such as the admonition `!!! note`, details or a tab
- In a Ruby file, the markup of RDoc: `+code+`, a title such as `== Usage`, or a label such as `NOTE::`
- In a C or C++ file, `-#` and `[TOC]` of Doxygen at the start of a line

It reads the prose that Tersely reads as CommonMark or GFM.
That is a Markdown file, a plain comment, and a doc comment of a Markdown format, such as rustdoc or the styles of mkdocstrings.
The readers of reStructuredText read its roles.
So a reStructuredText file and a docstring of the style `google`, `numpy` or `sphinx` have no finding.

## Why

Tersely reads such markup as text, so the rules read the marks as words of a sentence.

## Examples

The rule reports this text:

```python
# Call :func:`run` first.
x = 1
```

The rule does not report this text:

```python
# Call `run` first.
x = 1
```

## Resolve a finding

- Write the text in CommonMark or GFM.
- If a Python docstring contains roles of reStructuredText, name `google`, `numpy` or `sphinx` in `[doc-formats]`.
- Put markup that standard Markdown cannot write, such as a tab, between `tersely-off[markdown-dialect]: <why it stays>` and `tersely-on`.
