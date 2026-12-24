<!-- `UPDATE_GENERATED=1 cargo test --lib rules::page` writes this page from the code of the rule. Do not edit it. -->

# `restates-code`

A comment that repeats the code.

The default severity is `error`.
The rule checks comments, documents and commit messages.
The rule has no fix.

## What it reports

The rule reports a phrase that usually repeats the code, such as `This function returns` or `Loop through the`.
The phrase counts only at the start of a sentence, and the rule does not compare it with the code.

## Why

The reader sees the code or the signature, so the phrase adds no information.
A comment is worth its line only if it states what the code cannot state.
Examples are the reason for an approach, a failure without it, or a constraint.

## Examples

The rule reports this text:

```text
This function returns the merged font.
Iterate over all glyphs in the table.
```

The rule does not report this text:

```text
Return early because an empty table breaks FreeType.
Skip the record that this function returns.
This function does neither, because callers expect raw units.
Call it to get the value of the flag.
Pass the key, because this function returns the first match only.
```

## Resolve a finding

- Remove the words that only repeat the code, and retain each claim that the reader needs.
- If the sentence contains no such claim, delete it.
