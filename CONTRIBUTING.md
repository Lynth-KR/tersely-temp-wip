# Contributing to Tersely

Tersely takes issues and pull requests on GitHub.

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

Edit `ai/`, not the generated copies in `.claude/`.
Then write the copies with `UPDATE_GENERATED=1 cargo test --test sync`.
The test also writes the version and the agents of `.claude-plugin/plugin.json`.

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
