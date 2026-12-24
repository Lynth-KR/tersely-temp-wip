<!-- `UPDATE_GENERATED=1 cargo test --lib rules::page` writes this page from the code of the rule. Do not edit it. -->

# `passive-voice`

A be-verb followed by a past participle.

The default severity is `suggestion`.
The rule checks comments, documents and commit messages.
The rule has no fix.

## What it reports

The rule reports a be-verb with a past participle, such as `is drawn` or `is not deleted`.
One word can be between the two, but not a determiner, as in `is a named set`.
A participle that is only an adjective, such as `undefined`, is no finding.
The rule also reports a form of `get` right before a past participle, such as `gets run` or `got deleted`.

## Why

The passive voice does not say who does the action.
ASD-STE100 (Simplified Technical English), Issue 9, asks for the active voice (rule 3.6).
In descriptive text, it accepts a passive where the agent is unknown.
A passive is also correct where the actor does not matter, so the severity is `suggestion`.

## Examples

The rule reports this text:

```text
The glyph is drawn by FreeType.
The files were written to disk.
The value is not deleted by the cleanup.
The list is split in two.
The state was frozen here.
The test gets run twice.
The file got deleted by the cleanup.
```

The rule does not report this text:

```text
FreeType draws the glyph.
The engine writes the files to disk.
It is a named set.
The value is needed here.
The model and solver are gone.
The name is undefined here.
The branch is the merged one.
The synthetic fonts get a fixed date.
A model easily gets wrong by hand.
The parser gets the next token.
```

## Resolve a finding

- If the code shows the actor and the actor matters, name it in the active voice.
- Otherwise retain the passive.
