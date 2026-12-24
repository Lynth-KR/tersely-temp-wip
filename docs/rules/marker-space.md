<!-- `UPDATE_GENERATED=1 cargo test --lib rules::page` writes this page from the code of the rule. Do not edit it. -->

# `marker-space`

A line comment whose text follows its marker without a blank, such as `//text` or `## text`.

The default severity is `error`.
The rule checks only comments.
`tersely check --fix` applies its safe fix.
The fix changes no file of a language whose doc format `[doc-formats]` does not name.

## What it reports

The rule reports a line of a plain line comment whose text follows its marker (`//`, `#` or `--`) without a blank.
Examples are `//text` and `## Title`.
A banner, text that looks like code and a directive of another tool are no findings.

## Why

Tersely requires one form for every comment.
Other linters require the blank too, such as pycodestyle (E262, E265 and E266) and cpplint.

## Examples

The rule reports this text:

```python
#Count the rows.
x = 1
```

The rule does not report this text:

```python
# Count the rows.
x = 1
```

## Resolve a finding

- Put a blank between the marker and the text.
- If the comment is a doc comment, such as `/// text`, name its format in `[doc-formats]`.

If a letter or a digit follows the marker, the safe fix puts the blank there.
The rule has no fix for another character, such as the second `#` of `## Title`.
There, only the author knows whether `# ## Title` or `# Title` is right.
