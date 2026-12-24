<!-- `UPDATE_GENERATED=1 cargo test --lib rules::page` writes this page from the code of the rule. Do not edit it. -->

# `inline-html`

An HTML tag in a sentence that does not format a part of the sentence, such as `<pid>` or `<table>`.

The default severity is `error`.
The rule checks comments and documents.
The rule has no fix.

## What it reports

The rule reports an HTML tag in a sentence of Markdown.
A tag that formats a part of the sentence, such as `kbd`, `sub` or `br`, is no finding.
It reads a Markdown file, a plain comment, and a doc comment of a Markdown format, such as rustdoc, PHPDoc or Doxygen.
An end tag is a finding only without its start tag in the same paragraph.

In a `/** */` comment of Java with `java = "javadoc"` in `[doc-formats]`, each element of HTML is correct.
There, only a tag that is no element of HTML is a finding, such as `<pid>`.

These texts are no findings:

- An HTML block or an HTML comment
- A tag in a paragraph without text, such as a logo in a link

## Why

A parser of Markdown reads `<pid>` as a tag, so the name is missing from the text that the other rules read.
The text inside `<table>` or `<script>` is missing too.

## Examples

The rule reports this text:

```markdown
Send the signal to <pid> first.
```

The rule does not report this text:

```markdown
Send the signal to `<pid>` first.
```

## Resolve a finding

- Mark the text as code.
- Move the HTML element to a block of its own.
