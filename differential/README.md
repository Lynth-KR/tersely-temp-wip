# Differential tests of the doc comment readers

Each reader of `crates/proseloot/src/comments/doc_formats/` replicates a doc tool.
A harness here feeds the same source files to the tool and to Tersely, and compares what they decide for each comment row.
CI does not run the harnesses.
They need containers, downloads and minutes of run time.

## What it measures

For each row of each doc comment, the harness compares the role that the tool gives with the role that the reader gives.
The roles are prose, markup (a tag, a link definition, a directive) and code.
When the tool gives the column where the prose starts, the harness compares that too.
The row is the unit, because Tersely decides one role for each comment line, and every rule reads that decision.

The comparison covers the extraction as well, because both sides read the same source file.
Which lines form one comment, where a comment ends, and which comments a tool reads as doc comments all enter the result.

## Why this way

- The tool is the specification of its format.
  A port that follows the source of the tool can still differ in the details, and a test against the tool finds them.
- A tool gives blocks, not roles of lines.
  A helper in the language of the tool turns its output into one role for each source line, which is the oracle.
  The helper runs in a container of a pinned version, so the result names the tool version.
- Some tools give no positions.
  The helper then appends a unique word to each line that has text and feeds the changed input to the tool.
  It reads which words land in which part of the output.
  The word of the line `n` is `tsly<n>z` (`common/marker.py`).
  A word can change a rule of the tool that looks at the end of a line.
  The helper keeps such a rule in force, or the README of the format names it.
- A corpus finds the differences that real code has.
  A generator finds the ones that nobody has written yet.
  Each harness has both.
- The repository holds no corpus and no example of a specification.
  The scripts download them at a pinned version and check the SHA-256 of the archive.
  The examples of the CommonMark specification are CC BY-SA, which is one reason.

## Layout

```
differential/
  common/         the Python code that the harnesses share
  containers/     one folder for each tool: Containerfile, smoke.sh, and the helpers that the image builds
  <format>/       run.py, corpora.toml, generator, helper of the tool, README.md with the results
```

`common/` holds these modules:

| Module | Use |
|---|---|
| `schema.py` | the rows of a roles file, and how a role `null` of Tersely reads |
| `tersely.py` | runs `tersely debug roles`, with `--isolated` unless the caller names a configuration file |
| `compare.py` | joins the rows by path and line, counts them, and prints each difference with its source line |
| `marker.py` | the unique word of a line |
| `process.py` | runs a process in its own process group, and kills the whole group at the time limit |
| `container.py` | runs a command in an image with podman, and removes the container at the time limit |
| `fuzz.py` | writes the inputs of a run to files, and keeps the inputs of a run that hung |
| `corpus.py` | downloads and unpacks the corpora of a `corpora.toml` |
| `cli.py` | the options that every `run.py` has |

### Roles files

A roles file is JSON Lines, and both tools give one.
A row of the oracle has `path`, `line` (1-based), `role` and optionally `start`.
`role` is `prose`, `markup` or `code`.
`start` is the 1-based character column where the prose starts.

`tersely debug roles <path>...` prints one row for each comment row of each comment block, plain comments included.
Its fields are `path`, `line`, `block`, `format`, `role`, `start`, `source`, `text` and `markdown`.
`role` is `null` when the reader leaves the role open, which means prose when the row has text.
The command reads the paths and the configuration as `tersely check` does, so `--config` and `--isolated` apply.
It is not in `--help`, and its output can change in any release.

### Comparison

`compare.py` joins the rows of the oracle and of Tersely by path and line.
A row is the same when the roles are equal, and the starts are equal when both rows give one.
The report counts the rows that are the same, different, excused and missing.
A missing row is a row of the oracle that Tersely lacks.
It also counts the extra rows, by format.
An extra row is a row of Tersely with text that the oracle lacks.
Extra rows of the format `comment` are comments that no tool reads.
Extra rows of another format are comments that Tersely reads as doc comments and the tool does not.

A format passes a list of excuses to `compare`.
An excuse has a reason and a function that tells whether it covers a difference.
The function can look at the rows around the difference.
The report counts the rows of each excuse, so a known difference does not hide among the same rows.

### A format folder

- `run.py` runs from the repository root as `python3 -m differential.<format>.run`.
  It takes `--corpus [NAME...]`, `--fuzz N`, `--seed`, `--out`, `--timeout` and `--tersely` (`common/cli.py`).
  `--out` is a folder outside the repository, or the environment variable `DIFFERENTIAL_OUT`.
  It holds the corpora, the outputs, the reports and the logs.
  The exit status is 0 when no row is different or missing.
- `corpora.toml` lists each corpus with its `name`, `url`, `version`, `sha256` and `root`.
- The image of the tool is `localhost/tersely-docdiff-<tool>:<version>`, and `run.py` names it.
- `README.md` holds the results in the order of this file: what it measures, why, how, and the results with their conditions.

Each process of a run has a time limit, which `common/process.py` enforces on the process group.
A limit on a parent such as `cargo` leaves the child that does the work running, and an earlier fuzzer lost its input that way.
A run in a container also removes the container.
The generator writes each input to a file before the run.
The folder of a run that hung moves to `hung/` under the output folder.

## How to run

Build the image of a tool once, run the format, and read `report.txt` in the output folder.

```sh
export DIFFERENTIAL_OUT=$HOME/differential-out
cargo build --release
differential/containers/build.sh go 1.27.4
python3 -m differential.go.run --corpus go-stdlib --fuzz 3000 --seed 1
```

`TERSELY_BIN` names another binary than `target/release/tersely`.
Host code needs Python 3.13 and the standard library only, and podman runs the tools.
The checks of the harness code are `ruff format --check differential` and `ruff check differential`, which `pyproject.toml` configures.
CI runs these two.
`python3 -m unittest differential.common.test_common` tests the shared code.

## Tool containers

`containers/build.sh TOOL TAG` builds an image and runs `smoke.sh` in it.
It writes the logs to `$DIFFERENTIAL_OUT/containers`.
`containers/README.md` lists the images and what each tool gives.

## Results

| Format | Tool | Corpus | Result |
|---|---|---|---|
| Go doc | `go/doc/comment` of Go 1.27.4 | the standard library of Go 1.27.4 and generated files | `go/README.md` |
| Swift doc | the compiler, swift-markdown and `DocC` of the snapshot 2026-12-01-a | swift-argument-parser 1.8.2, swift-collections 1.3.0 and generated files | `swift/README.md` |
| `LuaCATS` | `LuaLS` `a58fc7b` with markdown-it 14.3.3 | `lazy.nvim` v11.17.5, the Lua runtime of Neovim v0.12.7 and generated files | `luals/README.md` |
| JavaScript, `js-doc-style` `jsdoc` and `jsdoc-markdown` | JSDoc 4.0.5 | lodash, the sources of JSDoc, and generated files | `jsdoc/README.md` |
| TypeScript | `TypeDoc` 0.28.20 | zod, the sources of `TypeDoc`, and generated files | `typedoc/README.md` |
| LDoc, `lua-doc-style` `ldoc` and `ldoc-markdown` | LDoc `e1dff24` with markdown.lua 0.34 | Penlight 1.15.0, the sources of LDoc and generated files | `ldoc/README.md` |
| Scaladoc | Scala 3 Scaladoc `7cb8343` and Scala 2.13.18 Scaladoc | Cats v2.13.0, the library of Scala 3 and generated files | `scaladoc/README.md` |
| Javadoc | `javac` of OpenJDK 21 (`DocTrees`) | Guava, Commons Lang, `java.base` of JDK 21 and generated files | `javadoc/README.md` |
| Doxygen | Doxygen 1.18.0 | the headers of Skia, fmt and spdlog, and generated files | `doxygen/README.md` |

The README of each format holds its results.
