# tersely

- `ai/` holds the source of the skills and the agents.
  The skills and the agents share text through `ai/shared/`: a line `{{include:NAME}}` takes the text of `ai/shared/NAME.md`, and an included text can include another.
- `.claude/` and the `version` and the `agents` of `.claude-plugin/plugin.json` come from `ai/` and `Cargo.toml`.
  Do not edit them by hand: `UPDATE_GENERATED=1 cargo test --test sync` writes them, and `cargo test` checks them.
- `.claude-plugin/marketplace.json` lists the plugin of this repository.
  It holds no version, so the `version` of `plugin.json` is the only one.
- `src/prose/rules/files/` holds the rules of prose, one Rust module for each, and each module holds a constant `Definition` with the examples of its rule.
  A rule of Tersely in Rust has no such module, so each rule has one implementation.
- Tersely is one binary in Rust (`src/`), and `proseloot` is its library of extraction.
  `src/lib.rs` lists the modules by layer, and `tests/architecture.rs` keeps each module to the modules of lower layers.
  `src/cli/` holds the commands and the output formats, `config.rs` the settings, and `lsp/` the language server.
- `crates/proseloot/` is the crate `proseloot`, a member of the Cargo workspace of the root.
  It reads a file into a `ProseMap`, which holds the units of prose of the file.
  The units come from comments, doc comments and documents, and each byte of a unit has its source place.
  It has no dependency on `tersely`, so the compiler keeps it from naming anything of Tersely.
  Its submodules are private, and `crates/proseloot/src/lib.rs` lists what Tersely uses, in four groups:
  - Reading: `read_code` reads a source file, `read_document` a Markdown or reStructuredText file, and `read_segments` turns segments into a `ProseMap`.
    `ReadOptions` holds the settings of a read, and `Config` builds it.
  - The model that a read makes and the rules read: `ProseMap`, `Unit`, `Segment`, `Scope`, `Span` and `Classified`.
  - The syntax of a comment: `Comment`, `Language`, the marker of a docstring, and the expressions for the lead and the hard break of a line.
  - The tokens of the code of a file without its comments, which the check of changes reads.
  A new item that Tersely needs goes into that list, and an item that only Tersely uses lives in Tersely.
  `Place::on` builds a place for a test, and it exists only with the feature `testing`, which `tersely` enables in its `[dev-dependencies]`.
  `crates/proseloot/src/dump.rs` writes a `ProseMap` as one line of JSON, and its places as runs that give each byte its place back.
  The command `proseloot dump FILE...` (`src/main.rs`, behind the default feature `cli`) prints that line for each file.
  `tersely` takes the library without `cli`.
- Tersely decides once which text is prose, and every rule reads that decision:
  - `crates/proseloot/src/comments/extract/` reads the comments of a file, and `crates/proseloot/src/comments/classify.rs` decides which comment lines are prose.
    `crates/proseloot/src/comments/doc_formats/` holds a reader for each format of doc comments that Tersely supports.
    A reader gives the role of each line of a doc comment (prose, markup or code) and where its prose starts.
    `DOC_FORMATS` in `crates/proseloot/src/comments/doc_formats.rs` lists the readers, and each reader names the languages and the markers that it takes.
    A new format adds a module and one entry to `DOC_FORMATS`.
    `jsdoc.rs` reads JSDoc and TSDoc, and `docstring.rs` reads the styles of Python docstrings.
    `rust.rs`, `go.rs`, `dart.rs`, `swift.rs` and `csharp.rs` read rustdoc, Go doc, Dart doc, Swift markup and C# XML comments.
    `doxygen.rs` reads C and C++ on the port of the comment parser of Clang in `clang_comment/`.
    `javadoc.rs` reads Java (`/** */` and the Markdown comments `///`), `kdoc.rs` reads Kotlin, and `scaladoc.rs` reads Scala.
    `go.rs` reads the `/* */` comments of Go too, and `csharp.rs` reads the `/** */` comments of C# too.
    `inline.rs` holds what the readers of Doxygen, Javadoc, KDoc and Scaladoc share.
    `commonmark.rs` holds the code and link definitions of Markdown, which the readers of Rust, Dart and Swift share.
    `cmark.rs` turns the blocks of a Markdown parser into roles.
    `comrak`, a port of cmark-gfm, parses Swift, and `pulldown-cmark` parses the other formats that read Markdown.
    `yard.rs` reads YARD, `ldoc.rs` reads LDoc on the port of `markdown.lua` in `ldoc/markdown_lua.rs`, and `luacats.rs` reads LuaCATS.
    The hidden command `tersely debug roles <path>...` prints each comment row as a JSON line.
    A line holds the role and the prose start that the reader gives, and the Markdown that the reader of Markdown gets.
    The command is not in `--help`, and its output can change in any release.
  - `crates/proseloot/src/prose/` reads the prose of each comment block and each Markdown file as units.
    A `Format` is the trait of a reader of prose, and two formats implement it.
    `markdown.rs` reads Markdown with `comrak`.
    `rst.rs` reads a reStructuredText file through the docstring reader, and then through `markdown.rs`.
    `sentences.rs` splits a unit into sentences with `sentencex` and seven corrections of its boundaries.
  - `src/prose/` holds the rules of prose: `rules/` runs them on a unit, and `check.rs` turns each match into a finding at its source place.
    `rules/rule.rs` defines a rule as its metadata and a `Matcher`, and `rules/files/` holds each rule as a static.
    `rules/unit.rs` gives every rule the same input: the masked text, the scope, the sentences, and the words.
    `rules/phrases.rs`, `rules/verb_particle.rs` and `rules/participle.rs` are the matchers that several rules share.
    A rule that compares words implements `Matcher` in its own file, and `rules/engine.rs` runs the rules that keep a regular expression.
    The rules `PassiveVoice` and `PassiveGet` read the participles of `participles.txt`, and `Tricolon` reads `adverbs.txt` and `comparatives.txt`.
    `tools/participles/` writes those files from the dictionary of Harper, and `participle-corrections.txt` holds the corrections of Tersely, for every rule or for one (`-word @be`).
  - `engine/` runs the reading and the rules for each file, in parallel.
  - `crates/proseloot/src/document.rs` holds the unit of a block, whose characters keep their source places.
  - `rules/` holds the rules of Tersely, one file for each, which read the units of comments and of Markdown files.
  - `fix/` holds the edits of `--fix`.
- `build.rs` puts `ai/` into the binary.
  The wheel of each platform holds the binary, which links both crates, and maturin builds it (`pyproject.toml`).
  The source distribution holds `crates/` too (`include` in `Cargo.toml`).
- The rules of prose apply to comments and to Markdown alike, and a test shows both.
  `Aligned`, `Banner`, `CommentedOutCode`, `CppLineComment` and `ExceptionReason` are about comments in code, so they apply to comments only.
  Two invariants of prose hold that:
  - No rule reads text that is not prose (`tests/cli/invariants.rs`).
  - The same prose gets the same findings in each kind of comment and in Markdown (`src/engine.rs`, which reads the examples of the rules).
- Run `cargo fmt --check`, `cargo clippy --all-targets --locked -- -D warnings` and `cargo test` before committing.
