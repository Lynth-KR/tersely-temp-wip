<!-- `UPDATE_GENERATED=1 cargo test --lib rules::page` writes this page from the code of the rule. Do not edit it. -->

# `malformed-doc-comment`

A doc comment that its doc tool cannot read.

The default severity is `error`.
The rule checks only comments.
The rule has no fix.

## What it reports

The rule reports a doc comment that breaks the grammar of its format, such as these:

- An inline tag of Javadoc without its closing brace
- A comment of C# whose XML is not well-formed

It reads the grammar of a doc comment only if `[doc-formats]` names its format, such as `java = "javadoc"`.
The page of each format says where the finding is and how Tersely reads the rest of the comment.

## Why

The doc tool rejects such a comment, drops a part of it, or reads its text in another way than the author expects.

## Examples

The rule reports this text:

```java
/** Opens {@code door. */
class A {}
```

The rule does not report this text:

```java
/** Opens {@code door}. */
class A {}
```

## Resolve a finding

Correct the markup as the message says.
