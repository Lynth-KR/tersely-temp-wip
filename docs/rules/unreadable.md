<!-- `UPDATE_GENERATED=1 cargo test --lib rules::page` writes this page from the code of the rule. Do not edit it. -->

# `unreadable`

A file that Tersely cannot read.

The default severity is `error`.
The rule has no fix.
Nothing can suppress the rule.

## What it reports

The rule reports a file that the check found and then cannot read, such as a file without read permission.
The check still reads the other files.

## Why

No rule checked the file, so the check must not pass it as clean.

## Resolve a finding

- Change the permissions of the file, so that the check can read it.
- Add the file to `exclude`.
