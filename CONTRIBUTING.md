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

Tersely builds with Rust and Go.
`rust-toolchain.toml` names the version of Rust, and `vendor/vale/go.mod` names the version of Go.

Edit `ai/`, not the generated copies in `.claude/`.
Then write the copies with `UPDATE_GENERATED=1 cargo test --test sync`.
The test also writes the version and the agents of `.claude-plugin/plugin.json`.

A change to the dependencies also changes `THIRD-PARTY-LICENSES.txt`.
Write it with `UPDATE_GENERATED=1 cargo test --test licenses -- --ignored`, which needs `cargo-about`.

Vale is the submodule `vendor/vale`, and `vale-patch/` holds the files that Tersely adds to it.
`build.rs` patches a copy of Vale and links it into the binary of Tersely.

Run these checks.
`cargo test` also runs `tersely check` on the whole repository.

```sh
git submodule update --init
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test
```

A change to `vale-patch/` also runs the Go tests of the patch, in a patched copy of Vale:

```sh
work=$(mktemp -d)
cp -R vendor/vale/. "$work" && rm -rf "$work/.git"
(cd vale-patch && find . -type f ! -name vale.patch -exec cp --parents {} "$work" \;)
(cd "$work" && git apply "$OLDPWD/vale-patch/vale.patch" && go test ./internal/lint ./internal/nlp -run Tersely -count=1)
```

[dco]: https://developercertificate.org/
