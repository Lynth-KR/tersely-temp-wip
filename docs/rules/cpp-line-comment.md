<!-- `UPDATE_GENERATED=1 cargo test --lib rules::page` writes this page from the code of the rule. Do not edit it. -->

# `cpp-line-comment`

A `/* */` comment on lines of its own in C++ or Objective-C.

The default severity is `error`.
The rule checks only comments.
The rule has no fix.

## What it reports

The rule reports a `/* */` comment on lines of its own in C++, Objective-C and Objective-C++.
A comment with code on its line, such as the label `/*verbose=*/` of an argument, is no finding.
Unless `associations` or `.vscode/settings.json` names its language, the rules of Vim determine whether a `.h` file is C, C++ or Objective-C.

## Why

These languages have two forms of a comment, and Tersely requires one form for every comment.

## Examples

The rule reports this text:

```cpp
/* The cache contains one entry. */
int x;
```

The rule does not report this text:

```cpp
// The cache contains one entry.
int x;
```

## Resolve a finding

- Delete `/*` and `*/`, and start each line with `//`.
- Start each line of a doc comment with `///`.
