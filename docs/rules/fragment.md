<!-- `UPDATE_GENERATED=1 cargo test --lib rules::page` writes this page from the code of the rule. Do not edit it. -->

# `fragment`

A short phrase that is not a sentence, next to a colon or after a parenthesis or conjunction.

The default severity is `suggestion`.
The rule checks comments and documents.
The rule has no fix.

## What it reports

The rule reports a short phrase before a colon, if text follows the colon in the same paragraph.
So a phrase that introduces a list, such as `The arms:`, is no finding.
The setting `fragment-words` is the largest number of words of such a phrase, 3 by default.
The rule also reports a sentence of so few words that opens with a parenthesis or with `And`, `Or`, `But`, `Nor` or `Yet`.
The first sentence of a doc comment or of a file header is no exception.

## Why

A phrase states no claim that a reader can check against the code.

## Examples

The rule reports this text:

```python
x = 1
# No message: the runner reports it.
```

The rule does not report this text:

```python
x = 1
# The test prints no message, because the runner reports the failure.
```

## Resolve a finding

- Write the full sentence that the phrase means.
- Delete a label such as `Note:`.
- Join a short sentence to the sentence before it.
