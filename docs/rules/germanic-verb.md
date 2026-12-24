<!-- `UPDATE_GENERATED=1 cargo test --lib rules::page` writes this page from the code of the rule. Do not edit it. -->

# `germanic-verb`

A basic verb of Germanic origin with many senses, such as `hold`, `keep`, `take` or `make`.

The default severity is `suggestion`.
The rule checks comments, documents and commit messages.
The rule has no fix.

## What it reports

The rule reports a basic verb of Germanic origin with many senses, such as `hold`, `keep`, `take` or `make`.
It cannot distinguish a literal sense from a figurative one, so its severity is `suggestion`.

These texts are no findings:

- A verb with one settled sense in programming, such as `read` and `set`
- A word after an article or a possessive, because it is a noun there
- The language `Go`
- A part of a name, such as `go/doc` or `reader.go`
- A form of `get` before a past participle, which `passive-voice` reports
- A verb of a phrasal verb, which `phrasal-verbs` reports

## Why

Such a verb is clear in its literal sense, but in a figurative sense it can allow two readings.

## Examples

The rule reports this text:

```text
This list holds the names.
The parser takes the label after it.
Make sure that the file exists.
The value comes from the cache.
The list contains what the table holds.
```

The rule does not report this text:

```text
This list contains the names.
Go reads the comment before a declaration.
The package go/doc and the file reader.go define the form.
The site go.dev defines the form.
The hold of the lock ends here.
A given key maps to one row.
The parser reads the label after it.
```

## Resolve a finding

- Use a verb with one clear meaning in the context, such as `contain`, `retain`, `accept` or `produce`.
- If the sense is literal, retain the verb.
