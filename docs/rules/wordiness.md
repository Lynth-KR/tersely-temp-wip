<!-- `UPDATE_GENERATED=1 cargo test --lib rules::page` writes this page from the code of the rule. Do not edit it. -->

# `wordiness`

A phrase of several words that a shorter form replaces.

The default severity is `suggestion`.
The rule checks comments, documents and commit messages.
The rule has no fix.

## What it reports

The rule reports a phrase that a shorter form can replace, such as `in order to` or `due to the fact that`.
One of these phrases can be exactly right in a sentence, so the severity is `suggestion`.
The rule skips the short phrases that are normal in technical text, such as `it is` and `type of`.
It also skips the phrases that another rule reports, such as `in most cases` (`hedging`).

## Why

A wordy phrase requires a reader to read more words for the same fact.

## Examples

The rule reports this text:

```text
We did this in order to save time.
The build fails due to the fact that the cache is stale.
```

The rule does not report this text:

```text
The build fails because the cache is stale.
We did this to save time.
It is a cache of type int.
In most cases the cache is warm.
```

## Resolve a finding

- If a shorter form has the same meaning, use it, such as `to` for `in order to` and `because` for `due to the fact that`.
- Otherwise retain the phrase.
