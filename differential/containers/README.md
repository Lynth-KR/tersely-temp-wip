# Tool containers

Each folder holds the `Containerfile` of one tool at a pinned version, and a `smoke.sh` that shows the output the harness reads.
Each image starts from `ubuntu:24.04`, except the Go image, which starts from `golang:1.27.4`.
They have bash and coreutils, so `distrobox create --image` can use them.
The images are for x86_64.

```sh
export DIFFERENTIAL_OUT=$HOME/differential-out
containers/build.sh doxygen 1.18.0
```

`build.sh TOOL TAG` builds `localhost/tersely-docdiff-<tool>:<tag>` and runs `smoke.sh` in it.
`podman run --rm -v "$PWD":/work:Z localhost/tersely-docdiff-<tool>:<tag> <command>` runs a tool on a folder.

## Images

| Image | Pinned versions |
|---|---|
| `doxygen:1.18.0` | Doxygen 1.18.0, the official Linux tarball |
| `swift:2026-12-01-a` | the Swift snapshot `swift-DEVELOPMENT-SNAPSHOT-2026-12-01-a`, swift-markdown and swift-docc built from source, the helpers `mdparse` and `docroles`, and the pins in `/opt/src/PINS.txt` |
| `lua:ldoc-e1dff24-luals-a58fc7b` | Lua 5.4.6, `luarocks` 3.8.0, LDoc `e1dff24`, penlight 1.15.0-1, markdown 0.34-1, lunamark 0.6.0-1, lpeg 1.1.0-2, `lua-language-server` `a58fc7b` built with `luamake` |
| `jvm:jdk21-scala3.11.0-RC1-20261208-7cb8343-scala2.13.18` | `openjdk` 21, coursier 2.1.24, Scala 3 scaladoc `3.11.0-RC1-bin-20261208-7cb8343-NIGHTLY`, Scala 2.13.18 scaladoc |
| `node:22.23.5-jsdoc4.0.5-typedoc0.28.20` | Node 22.23.5, jsdoc 4.0.5, typedoc 0.28.20, TypeScript 6.0.3 |
| `go:1.27.4` | Go 1.27.4, whose `go/doc/comment` the helper of `differential/go/` calls |

The tag of an image is the version that its format README names.

## Pins that differ from the readers

- Scala 3 has no release that matches the reader.
  The reader follows `scala/scala3` at `7cb8343`, so the image uses the nightly of that commit.
  Release 3.10.1 and 3.10.2-RC2 differ in `Cleaner.scala` and `Comments.scala`.
  The nightly repository (`repo.scala-lang.org/artifactory/maven-nightlies`) sometimes answers 502 or 503, and the build then needs a rerun.
- The `CommentFactoryBase.scala` of the Scala 2.13 reader equals the one of `v2.13.18`.
- swift-docc `eef84f8` is a commit after the snapshot tag of 2026-12-01, whose docc is `de1523c`.
  The image pins it by hash.
  Some dependencies of docc follow its main branch (markdown, lmdb, symbolkit), and the image pins them to the snapshot tag.
  It pins nio and the others to a tag.
  Nothing shows that these are the dependency commits that the reader followed.
- swift-markdown resolves to `ea1d88b` at the snapshot tag, which is the reader's.
- Typedoc 0.28.20 declares TypeScript 5.0.x to 6.0.x.
  The image takes 6.0.3, the version of the development dependency of typedoc.
- `luamake rebuild` builds the binary of `lua-language-server` in `/opt/lls/bin`, and `/usr/local/bin/lua-language-server` calls it.
- The installers `scaladoc3`, `scalac3` and `scaladoc2` are `java -cp` wrappers.
  A coursier bootstrap file does not match the classpath search of scaladoc.

## What each tool gives to compare

| Tool | Command | Structure and positions | What is missing |
|---|---|---|---|
| Doxygen | `GENERATE_XML=YES` and `XML_PROGRAMLISTING=YES` in the Doxyfile, then `doxygen Doxyfile` and `xml/<file>_8cpp.xml` | `<para>`, `<programlisting>` and `<parameterlist>` in `<detaileddescription>`, and `<location line=...>` | the lines of a comment: only the line of the declaration. Spaces in code are `<sp/>`. |
| swift-markdown | `mdparse < body.md` (`Document(parsing:).debugDescription(options: .printSourceLocations)`) | line and column ranges for each node, as in `Paragraph @1:1-1:18` | it reads the body without the `///` markers, so the columns differ from the file. The caller removes the leading indent. |
| Swift compiler and `DocC` | `swift package dump-symbol-graph --minimum-access-level private` for a package, `swiftc -emit-symbol-graph` for files, then `docroles` (`differential/swift/`) | the lines of each doc comment of a symbol graph with their source ranges, and the roles of the lines as `DocC` reads them | comments of no symbol, and declarations that the graph omits: tests, inactive `#if` branches and `unavailable` declarations |
| `docc` | `docc convert <X>.docc --fallback-display-name X --fallback-bundle-identifier org.example.X --output-path out`, then `out/data/documentation/*.json` | rendered JSON (`abstract`, `primaryContentSections`) | positions. A symbol comment needs a symbol graph (`--additional-symbol-graph-dir`). |
| LDoc | `helper/ldocroles.lua` of `differential/ldoc/`: it appends a word to each line and runs LDoc with `all = true` and HTML output | the pages of each module, where the words land in the text, in a `<pre>`, or in a name or a type | positions: the harness finds each line by its word. The item tables of `--filter pl.pretty.dump` hold the raw text, not what the formatter makes of it. |
| `lua-language-server` | `mkdir out; lua-language-server --doc=<dir> --doc_out_path=$PWD/out --logpath=<dir>/log --metapath=<dir>/meta`, then `out/doc.json` | `start` and `finish` (line, column), `desc` and `rawdesc` of `defines` and `fields` | `out` must exist first. `desc` is Markdown that the server has changed (`@*param*` and others). |
| Scaladoc 3 | `mkdir cls out; scalac3 -classpath "$(cat /opt/scala3-cp.txt)" -d cls F.scala; scaladoc3 -d out -project P -classpath "$(cat /opt/scala3-cp.txt)" cls` (`-comment-syntax wiki` for wiki) | the comment bodies in `out/**/*.html` | positions and JSON. The output folder must exist, and the input is a folder of TASTy files. |
| Scaladoc 2.13 | `mkdir out; scaladoc2 -classpath "$(cat /opt/scala2-cp.txt)" -d out F.scala` | `out/**/*.html` | positions. |
| JSDoc | `jsdoc -X F.js` (`-c md.json` with `{"plugins":["plugins/markdown"]}` for Markdown) | doclet JSON: `comment`, `description`, `params`, `returns`, `meta.lineno`, `columnno` and `range` | positions inside a doclet. The default configuration does not process Markdown. |
| `typedoc` | `typedoc --name N --tsconfig tsconfig.json --entryPoints F.ts --json out.json` | `comment.summary` and the parts of `blockTags` (`kind` is `text`, `code` or `inline-tag`) | positions of the parts. `sources` gives the line of the declaration. |
| `go/doc/comment` | the helper of `differential/go/` | the blocks of a comment text | positions. The helper uses the unique word of `common/marker.py`. |
