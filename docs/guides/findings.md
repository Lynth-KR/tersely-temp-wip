# Resolve a finding

Each finding names its rule, and the page of that rule describes how to resolve it.
[Rules](../rules/index.md) lists the pages, and `tersely rules RULE` prints one.

A warning or a suggestion marks a candidate.
Change the text only if it breaks the rule.

## Change the text

Most findings need a change of the text, and only its author knows the right one.
`tersely check --fix` fixes the findings that a safe fix covers, such as those of `marker-space` (see [Fixes](../reference/fixes.md)).

## Mark a name of code as code

No rule of prose reads code, so write a name of code in backticks.
In a doc comment, use the mark of its format, such as `{@code ...}` in Javadoc.

## Change the configuration

If the same finding is wrong in many places, a setting can say what the text is:

- [`token-ignores`](../configuration/prose.md#token-ignores) names a word that is not prose, such as the name of a product.
- [`lowercase-words`](../configuration/rules.md#lowercase-words) names a word that can start a sentence in small letters, such as `npm`.
- [`line-tags`](../configuration/prose.md#line-tags) and [`paragraph-tags`](../configuration/prose.md#paragraph-tags) name the tags of plain comments, and [`doc-comments`](../configuration/prose.md#doc-comments) names the tags of a doc format.
- [`block-ignores`](../configuration/prose.md#block-ignores) names a whole comment or a whole line that is not prose, such as a license notice.
- [`doc-formats`](../configuration/prose.md#doc-formats) names the doc tool that reads the doc comments.

If the project does not follow a rule, lower its severity to `suggestion` in [`severity`](../configuration/severity.md#severity) or [`per-file-severity`](../configuration/severity.md#per-file-severity).

## Suppress one finding

If a finding is wrong at one place, suppress it with a directive that contains a reason of at least three words:

```python
# tersely-ignore-next-line[modals]: the next line quotes a style guide.
# You should restart the server.
```

[Directives](../reference/directives.md) describes the other forms, and their place in a document and in a doc comment.
For markup of a Markdown dialect, such as an admonition of mkdocs, use the directives that [Other dialects of Markdown](../concepts/prose.md#other-dialects-of-markdown) shows.

## Retain code in a comment

Put an example in a fence.
To retain commented-out code on purpose, put it between `tersely-off[code-like-comment]: <reason>` and `tersely-on`.
`line-length` and `cpp-line-comment` still apply to it, so name them too where they report it.
The page of [`code-like-comment`](../rules/code-like-comment.md) describes the other cases, such as prose that looks like code.

## Postpone the old errors

A project with many old errors can record them in the [suppressions file](../reference/suppressions-file.md), so the check reports only new errors.
