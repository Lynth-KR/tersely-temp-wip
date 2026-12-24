<!-- `UPDATE_GENERATED=1 cargo test --lib rules::page` writes this page from the code of the rule. Do not edit it. -->

# `nesting-depth`

A text that nests more than 100 levels, from which Tersely reads no prose.

The default severity is `error`.
The rule checks comments, documents and commit messages.
The rule has no fix.

## What it reports

The rule reports a comment, a document, a commit message or the reason of a directive that nests more than 100 levels.
A level is a list, a block quote, or an HTML `blockquote`, `ul`, `ol` or `dl`.
In some formats, a tag or a directive that contains text is a level too.
The finding is at the opener of level 101.

## Why

The limit prevents an input from exhausting the stack or the time of the check.
Tersely reads no prose from such a text, so no rule of prose checks it.
In a plain comment, only the run of lines that nests too deep remains unread.

## Examples

The rule reports this text:

```markdown
>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>> The door opens.
```

The rule does not report this text:

```markdown
> The door opens.
```

## Resolve a finding

Flatten the text, so that at most 100 levels nest.
