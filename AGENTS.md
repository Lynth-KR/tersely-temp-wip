# tersely

- `ai/` contains the source of the skills and the agents.
  The skills and the agents share text through `ai/shared/` and the other folders of `ai/`.
  A line `{{include:NAME}}` is replaced with the text of `ai/shared/NAME.md`, `{{include:target/NAME}}` with `ai/targets/<target>/NAME.md`, and `{{include:DIR/NAME}}` with `ai/DIR/NAME.md`.
  An included text can include another, and `{{target_dir}}` expands to `.claude` or `.agents`.
- `.claude/skills/`, `.claude/agents/`, `.agents/skills/` and `.agents/agents/` are generated from `ai/`.
  Do not edit them by hand: `UPDATE_GENERATED=1 cargo test --test sync` writes them, and `cargo test` checks them.
- `build.rs` embeds `ai/` in the binary, and maturin builds the wheel of each platform (`pyproject.toml`).
- `tests/architecture.rs` lists the top-level modules by layer, and restricts each of them to the modules of lower layers.
  Its table `PARSE_LAYERS` restricts each module of `src/parse/` in the same way.
  `tests/architecture.rs` also checks that no reader of a doc format uses another reader.
  It limits a file of production code to 1,000 lines, except a port, which `tests/licenses/ports.toml` lists.
- Code that changes with a doc tool belongs to the reader of that tool in `src/parse/doc_comments/`, even if another reader contains similar code.
  Code that changes with a parser library or with a rule of Tersely belongs to a module that the readers share.
- Tersely determines once which text is prose (`src/parse/`), and every rule reads that decision.
  The rules of prose apply to comments and to Markdown alike.
  Two invariants guarantee that:
  - No rule reads text that is not prose (`tests/cli/invariants.rs`).
  - The same prose receives the same findings in each kind of comment and in Markdown (`src/check/engine/tests.rs`, which reads the examples of the rules).
- The rendered output of a tool is not a criterion for a reader, a rule or a fix.
  The criterion is which bytes of the source text are prose, markup or code, and where each block ends.
  The source code of a tool is evidence only for the syntax that its parser reads.
  A difference that appears only in the rendered output is not a defect.
- Before you call a behavior of a reader, a rule or a fix a defect, answer the three questions below.
  If the first or the last answer is no, or if the second question has no answer, the behavior is not a defect.
  - Do authors write such text in ordinary use?
    An input that you invent from the grammar of a tool shows only that the behavior exists.
    The absence of the text from a corpus does not prove that no author writes it.
  - Which bytes does Tersely wrongly read as prose, markup or code, or which block boundary is wrong?
  - Does the code of Tersely cause the error?
    If the upstream grammar or tool causes a missed finding, Tersely adds no workaround for it.
- Even if the three questions above indicate a defect, a finding is not a defect if the author improves the text by resolving it.
  For example, `sentence` can report commented-out code, and the author resolves that finding by deleting the code.
  Check whether the message of such a finding needs a change instead.
  The message of `ambiguous-sentence-boundary` claims no cause, but states what is ambiguous and names the fix for each case.
- `src/parse/` separates extraction (readers) from judgment (`src/parse/judge/`).
  Readers discard only text that syntax, directives, or `block-ignores` prove is not prose.
  The judgment stage classifies ambiguous text (tables, banners, code, code labels) by shape, and prose rules (`src/prose/`) lint only the resulting prose.
- When a layer contract changes, update its callers to compute from the new contract instead of adding off-contract outputs for compatibility.
  Fix defects at the layer where the broken invariant lives, and lock the invariant with a test.
- `src/prose/rules/files/` contains the rules of prose, one module for each, and each module contains a `static` `Rule` with the examples of its rule.
- The code of each rule contains its explanation, and its examples where a text can show the fault.
  `src/rules/page.rs` writes the page of a rule from them, which `tersely rules RULE` prints and `docs/rules/` contains.
  Do not edit a page by hand: `UPDATE_GENERATED=1 cargo test --lib rules::page` writes the pages, and `cargo test` checks them.
- The doc comments of the arguments of clap are the text of `--help` and of `docs/reference/commands.md`.
  They are in `src/main.rs`, `src/frontend/cli.rs`, `src/frontend/cli/check.rs` and `src/settings/config.rs`.
  `UPDATE_GENERATED=1 cargo test --bin tersely` writes that page, and `cargo test` checks it.
- `tools/participles/` writes the word lists of the rules of prose from the dictionary of Harper.
  Add corrections to `src/prose/participle-corrections.txt`, not to the written lists.
- The table in `src/parse/tool_directives/table.rs` contains the directives of other tools that the readers recognize, and its test checks the examples of each row.
- Rust code follows `docs/dev/coding_style.md`, beyond what rustfmt and RFC 430 decide.
  Before naming or renaming a symbol, verify what it represents in the code and its upstream source.
  Check where it is constructed, what it contains, and what consumes it.
  Name from that definition, and do not enforce a crate-wide glossary when distinct concrete names are clearer.
- Comments and repository prose follow `ai/shared/form-defaults.md`.
  When editing a function, update its comments to match those rules as well.
- Run `cargo fmt --check`, `cargo clippy --all-targets --locked -- -D warnings` and `cargo test` before committing.
