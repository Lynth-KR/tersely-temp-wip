<!-- `UPDATE_GENERATED=1 cargo test --lib rules::page` writes this page from the code of the rule. Do not edit it. -->

# `javadoc-markdown-in-html`

A code span or a fence of Markdown in a `/** */` comment of Java, where Javadoc reads no Markdown.

The default severity is `error`.
The rule checks only comments.
The rule has no fix.

## What it reports

The rule reports a code span (`` `x` ``) or a fence of Markdown in a `/** */` comment of Java.
It reads the file only if `[doc-formats]` contains `java = "javadoc"`.

These texts are no findings:

- A word in the form `` `word' ``, as older Java code writes it
- Other Markdown, such as `**bold**` and `[Name]`, because HTML text can contain such marks for another reason

## Why

Javadoc reads Markdown only in a `///` comment, so a code span and a fence are plain text in a `/** */` comment.

## Examples

The rule reports this text:

```java
/** Returns the `size`. */
int size();
```

The rule does not report this text:

```java
/// Returns the `size`.
int size();
```

## Resolve a finding

- Write the markup of Javadoc, such as `{@code x}` or `<pre>{@code ...}</pre>`.
- If the project uses the Javadoc of JDK 23 or later, convert the comment to `///`.
