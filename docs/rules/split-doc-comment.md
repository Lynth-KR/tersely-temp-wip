<!-- `UPDATE_GENERATED=1 cargo test --lib rules::page` writes this page from the code of the rule. Do not edit it. -->

# `split-doc-comment`

A doc comment that a plain comment, a blank line or an attribute splits.

The default severity is `error`.
The rule checks only comments.
The rule has no fix.

## What it reports

The rule reports what splits the doc comments that a doc tool joins, at its first line.
It reads a language only if `[doc-formats]` names its format:

- In Rust (`rustdoc`), a plain comment, a blank line or an attribute between two doc comments of one item
- In Swift (`docc`), a plain comment between two doc comments of one group, or the blank line before that plain comment
- In Zig (`zigdoc`), a blank line or a plain comment between two doc comments of one run of `///` or of `//!`
- In C# (`xmldoc`), a blank line between two doc comments, which Roslyn writes into one `member` element
- In Dart (`dartdoc`), a blank line or a plain comment between two `///` comments, which the spec of dartdoc joins
- In Lua (`luacats`), a plain comment between two doc comments, which `LuaLS` joins

These texts are no findings:

- Doc comments that touch, such as `///` and a `/** */` on the next line
- The `//!` comments right after the `{` of the body of a Rust item
- A blank line right above a doc comment of Swift, because it starts a new group
- A change of the marker in Zig, from `//!` to `///`
- A plain comment between two doc comments of C#, because Roslyn drops the doc comments before it

If a Rust item has a `doc` attribute with a value, such as `#[doc = "..."]`, Tersely reads no outer doc comment after it.
So the rule reports nothing there.
The attribute `#![doc = "..."]` does the same for the inner doc comments.

## Why

The doc tool reads the doc comments as one text, and Tersely reads each part alone.

## Examples

The rule reports this text:

```rust
/// Reads the file.
// A plain comment.
/// Returns its text.
fn read() {}
```

The rule does not report this text:

```rust
// A plain comment.
/// Reads the file.
/// Returns its text.
fn read() {}
```

## Resolve a finding

- Move a plain comment out of the doc comment, or delete it.
- Move an attribute above or below the doc comment.
- Delete the blank line, or write an empty doc comment line there.
