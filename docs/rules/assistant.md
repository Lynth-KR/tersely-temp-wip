<!-- `UPDATE_GENERATED=1 cargo test --lib rules::page` writes this page from the code of the rule. Do not edit it. -->

# `assistant`

Chat-assistant voice.

The default severity is `error`.
The rule checks comments, documents and commit messages.
The rule has no fix.

## What it reports

The rule reports a phrase of a chat assistant, such as `I hope this helps` or `Great question`.

## Why

Such a phrase remains in a text that a model wrote, and it states no fact about the subject.
An author almost never writes it on purpose, so the severity is `error`.

## Examples

The rule reports this text:

```text
Great catch! I hope this helps.
Feel free to ask if you have any questions.
```

The rule does not report this text:

```text
Fix the off-by-one bound in the loop.
```

## Resolve a finding

Delete the phrase, or state the fact or the instruction without it.
