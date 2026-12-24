<!-- `UPDATE_GENERATED=1 cargo test --lib rules::page` writes this page from the code of the rule. Do not edit it. -->

# `capital-start`

A sentence that starts with a small letter.

The default severity is `error`.
The rule checks comments and documents.
The rule has no fix.

## What it reports

The rule reports a sentence of prose that starts with a small letter.
It also reads the text of a tag, such as the description of a parameter.

These texts are no findings:

- A sentence that starts with code, a digit or a mark
- An item of a list after a sentence that ends with a colon, because the list continues that sentence
- The reason of a directive of Tersely

## Why

Tersely requires one form for every comment, so each sentence starts with a capital letter and ends with a stop.

## Examples

The rule reports this text:

```python
# the count of rows starts at one.
x = 1
```

The rule does not report this text:

```python
# The count of rows starts at one.
x = 1
```

## Resolve a finding

- Start the sentence with a capital letter.
- Mark a name of code as code.
- Add a name that starts in small letters, such as `npm`, to the setting `lowercase-words`.
