<!-- `UPDATE_GENERATED=1 cargo test --lib rules::page` writes this page from the code of the rule. Do not edit it. -->

# `product-centric`

A product that allows, enables, lets or permits a user.

The default severity is `suggestion`.
The rule checks comments, documents and commit messages.
The rule has no fix.

## What it reports

The rule reports a phrase in which a product permits something to a user, such as `allows you to` and `lets users`.
A comment can also ask the implementer to allow something, such as `Allow the user to edit the file.`.
The rule cannot distinguish the two, so its severity is `suggestion`.

## Why

In `The flag allows you to skip the cache`, the subject is the product, and the reader is only its object.

## Examples

The rule reports this text:

```text
This flag allows you to skip the cache.
The option lets users pick a mode.
```

The rule does not report this text:

```text
Pass the flag to skip the cache.
Pick a mode with the option.
The option lets the parser skip a tab.
```

## Resolve a finding

- Write what the reader does, such as `Pass the flag to skip the cache.`.
- If a comment asks the implementer to permit something, retain the phrase.
