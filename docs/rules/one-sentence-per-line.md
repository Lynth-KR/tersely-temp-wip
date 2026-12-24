<!-- `UPDATE_GENERATED=1 cargo test --lib rules::page` writes this page from the code of the rule. Do not edit it. -->

# `one-sentence-per-line`

Two sentences on one line.

The default severity is `error`.
The rule checks comments and documents.
The rule has no fix.

## What it reports

The rule reports a sentence that starts on the line where another sentence ends.
A stop without a blank after it, such as the one in `os.Exit`, does not end a sentence.
Neither does the stop of `et al.`, `cf.` or `vs.`.

## Why

With one sentence on each line, a diff shows each changed sentence and no other.

## Examples

The rule reports this text:

```python
# Read the file. Then parse it.
```

The rule does not report this text:

```python
# Read the file.
# Then parse it.
```

## Resolve a finding

Start each sentence on a line of its own.
