# Directives

If a finding is wrong, suppress it with a directive, such as this comment:

```python
# tersely-ignore-next-line[modals]: the next line quotes a style guide.
# You should restart the server.
```

A directive names the rules that it suppresses, and its reason follows a colon.
No directive disables every rule.
`check-msg` reads no directive.
`check --ignore-directives` disables every directive, and reports no finding about a directive.

## The directives

### `tersely-ignore`

`tersely-ignore[Rule, Rule]: <reason>` suppresses the rules on the line of the directive.

### `tersely-ignore-next-line`

`tersely-ignore-next-line[Rule, Rule]: <reason>` suppresses the rules on its own line and on the next line.

### `tersely-off` and `tersely-on`

`tersely-off[Rule, Rule]: <reason>` suppresses the rules from its line to the line of the next `tersely-on`:

```python
# tersely-off[british]: this block quotes a document in British English.
# The colour is red.
# tersely-on
```

`tersely-on` closes each open `tersely-off` and `tersely-not`, and it accepts no rule list and no reason.

### `tersely-ignore-file`

`tersely-ignore-file[Rule, Rule]: <reason>` suppresses the rules in the whole file, wherever the directive is.

### `tersely-not`

`tersely-not[aligned, banner, code-like-comment]: <reason>` says that a judgment of the shape of a plain comment is wrong.
It applies from its line to the line of the next `tersely-on`.
The named judgments do not run there, and the lines read as prose, so every rule reads them.

`tersely-not` names only `aligned`, `banner` and `code-like-comment`, the rules that report a judgment.
`tersely-not: <reason>` without a rule list disables each judgment there, also those that no rule reports, such as the label of code after `#endif`.

## The rule list and the reason

Each directive except `tersely-not` and `tersely-on` needs a rule list.
The list can name each rule except `suppression` and `unreadable`, because nothing can suppress these rules.
A directive that names `unused-suppression` suppresses nothing.

Each directive except `tersely-on` needs a colon and a reason of at least three words after it.
The reason is prose, so it ends with a stop.
Each rule reads it, except the rules that its directive names, so it can cite what those rules report.
The rules read only the reason of a directive.

A directive of Tersely is not a linter exception, so `exception-reason` does not read it.

## The place of a directive

### In a code file

A directive is a comment, in any comment syntax that Tersely reads.
[In a doc comment](#in-a-doc-comment) describes the form of a directive in a doc comment.

### In a Markdown file

A directive is an HTML comment outside code.
It is on a line of its own, or after the text of a line:

```markdown
<!-- tersely-ignore-next-line[modals]: the next line quotes a style guide. -->
You should restart the server.
Then you should clear the cache. <!-- tersely-ignore[modals]: the line quotes a style guide. -->
```

A directive on a line of its own is a block, so it splits a paragraph, a list or a block quote around it.
A directive after the text of a line splits no block.
On a line that ends with a hard line break, the two spaces or the backslash follow the directive.
The width of the line does not count the directive.

### In a reStructuredText file

A directive is a comment of reStructuredText on a line of its own.
Put `tersely-ignore-next-line` directly above its line, without a blank line between them:

```rst
.. tersely-ignore-next-line[modals]: the next line quotes a style guide.
You should restart the server.
```

## In a doc comment

The format of a doc comment determines the form of a directive in it.
So Tersely reads the forms below only where [`[doc-formats]`](../configuration/prose.md#doc-formats) names the format of the language.
The directive is outside code.

### Doc comments of Markdown

The doc comments of Rust, Swift, Objective-C, Objective-C++, JavaScript, TypeScript, Ruby, Kotlin, Dart, Lua, PHP and Scala are Markdown.
So is a doc comment with [markers of the project](../formats/index.md#custom-doc-comment-markers).
The directive there is an HTML comment, as in a Markdown file:

```rust
/// Reads the file.
/// <!-- tersely-ignore-next-line[modals]: the next line quotes a style guide. -->
/// You should read it.
/// You should close it. <!-- tersely-ignore[modals]: the line quotes a style guide. -->
```

If a `*/` closes a block comment after the directive, the width of the line still counts the `*/`.

The summary of a doc comment of PHP is plain text.
So the directive there is a line that opens with `tersely-`, and it cannot follow the text of a line.

### Doc comments of C#

The doc comments of C# are XML, so the directive is an XML comment.
It has the form and the places of the HTML comment above.

### Docstrings of the Google, NumPy and Sphinx styles

In a docstring of the style `google`, `numpy` or `sphinx`, a directive is a comment of reStructuredText on a line of its own.
Directly below a line of a paragraph, it is text of that paragraph, so put a blank line before it.
In a section of the Google style, such as `Args:`, it can be directly above a field, at the indent of the fields:

```python
def read(path, mode):
    """Read the file.

    Args:
        path: The path of the file.
        .. tersely-ignore-next-line[modals]: the next line quotes a style guide.
        mode: You should pass a mode.
    """
```

In the NumPy style, a description starts below the line of its field.
So `tersely-ignore-next-line` belongs above the description, at its indent.
A pair of `tersely-off` and `tersely-on` can be at the indent of the fields in both styles.
napoleon reads a directive at the indent of the fields as a field, so the rendered documentation can show it.

### Docstrings of the `mkdocstrings-` styles

These docstrings are Markdown, so the directive is an HTML comment.
It can follow the text of a line, or be on a line of its own at the indent of the fields:

```python
def read(path, mode):
    """Read the file.

    Args:
        path: The path of the file.
        mode: You should pass a mode. <!-- tersely-ignore[modals]: the line quotes a style guide. -->
    """
```

In the style `mkdocstrings-numpy`, `tersely-ignore-next-line` belongs above the description of a field, at its indent.
Griffe reads a directive at the indent of the fields as a field, so the rendered documentation can show it.

### Other doc comments

The other doc comments, such as those of Zig, Go, Java, C and C++, read a line that opens with `tersely-`:

```cpp
/// tersely-ignore-next-line[modals]: the next line quotes a style guide.
/// You should restart the server.
```

The rendered documentation shows that line.

## The findings about directives

An invalid directive is a [`suppression`](../rules/suppression.md) finding, and the page of that rule lists the cases.
An invalid directive suppresses no finding, but an invalid `tersely-not` can still disable its judgments.

A directive that suppresses no finding of a rule that it names is an [`unused-suppression`](../rules/unused-suppression.md) finding for that rule.
A `tersely-not` that disables no judgment is one too.
With `--select`, a directive that names a rule that the check did not run produces no such finding.
