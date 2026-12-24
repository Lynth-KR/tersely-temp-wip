# Contributing to Tersely

Tersely accepts issues and pull requests on GitHub.

## Sign off your commits

Tersely uses version 1.1 of the [Developer Certificate of Origin][dco] (DCO).
With the DCO, you state that you have the right to submit your contribution under the license of Tersely, which is MIT.
To make this statement, add a `Signed-off-by` line with your name and email to each commit:

```sh
git commit -s
```

The line must name the author of the commit.
If a commit of a pull request has no such line, the check of the pull request fails.
To sign off the commits that you already made, run `git rebase --signoff main`, and then push again.

## Before you open a pull request

Tersely builds with Rust.
`rust-toolchain.toml` names the version of Rust.

Edit `ai/`, not the generated copies in `.claude/` and `.agents/`.
Then write the copies with `UPDATE_GENERATED=1 cargo test --test sync`.

Edit the explanation of a rule in its code, not the pages in `docs/rules/`.
Then write the pages with `UPDATE_GENERATED=1 cargo test --lib rules::page`.

Edit the doc comments of the arguments of clap, not `docs/reference/commands.md`.
Then write that page with `UPDATE_GENERATED=1 cargo test --bin tersely`.

A change to the dependencies also changes `THIRD-PARTY-LICENSES.txt`.
Write it with `UPDATE_GENERATED=1 cargo test --test licenses -- --ignored`, which needs `cargo-about`.

Run these checks.
`cargo test` also runs `tersely check` on the whole repository.

```sh
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test
```

[dco]: https://developercertificate.org/
