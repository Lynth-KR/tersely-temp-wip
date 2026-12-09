# Javadoc against the compiler of the JDK

## What it measures

The role of each row of the `/** */` doc comments of Java files, as `Javadoc` (`crates/proseloot/src/comments/doc_formats/javadoc.rs`) decides it, against the doc trees of `javac`.
A description is prose, and so are a `{@literal}` text, the label of a link and the text of `{@summary}`.
The markup of a tag, an HTML tag, an HTML comment and a table is markup.
So is the value of `@see`, `@since`, `@author`, `@version`, `@hidden`, `@spec` and `@serial include`.
`<pre>`, `<code>`, `{@code}` and the body of `{@snippet}` are code.
A tag that `javac` rejects, such as `@param` with no name, is text.
The first line of a tag that the standard doclet does not know is markup.
When a row opens with markup and holds prose, the helper also gives the column where the prose starts.
A row that opens with prose, or with inline code, has no start.
A heading on one line has no start, because the reader writes it as a Markdown heading.

The `///` comments of JEP 467 are not in the comparison: JDK 21 does not read them.

## Why this way

The compiler is the tool of the format.
Its public API (`com.sun.source.doctree` and `DocTrees`) gives each node of a doc comment with its source positions.
The helper (`helper/DocRoles.java`) only calls that API.
From the nodes it gives each source character one of four kinds: prose, code, markup, and the syntax of an inline tag.
Then it gives each row a role.
The helper holds the rules of ADR 22 that the doc tree does not carry.
They are the first line of an unknown tag, `<code>`, `<table>`, `<pre>` and the one-line heading.

The corpora serve as input only.
The scripts download each corpus at a pinned version, and the repository holds none.

## How

`run.py` runs the helper in the image `localhost/tersely-docdiff-jvm:jdk21-scala3.11.0-RC1-20261208-7cb8343-scala2.13.18` (`../containers/jvm/`), which mounts the corpus read-only.
The helper compiles in the container, and it parses the files in batches of 200 with no attribution.
Tersely reads the same folder with `tersely debug roles --isolated`.
The comparison is `common/compare.py` with this excuse:

- `javac` reads a comment that opens with `/***` as a doc comment, and Tersely reads it as a plain comment.

`generate.py` writes files of random doc comments from the parts that the two tools tell apart.
Well formed comments are the most.
About one comment in ten holds one broken part.
A batch of 100 files runs in one process of the helper and one of Tersely.
A batch that hangs or differs stays in the output folder.

```sh
export DIFFERENTIAL_OUT=$HOME/differential-out
python3 -m differential.javadoc.run --corpus
python3 -m differential.javadoc.run --fuzz 3000 --seed 3
```

`corpora.toml` pins Guava, Apache Commons Lang and the `java.base` module of JDK 21 by the SHA-256 of their archives.

## Results

The conditions are x86_64 Linux, podman 5.7.0, `openjdk` 21.0.13.1 in the image of the JVM, and the release build of this repository.
The corpus run takes about 20 seconds when the archives are in the cache, and 3,000 generated files take about 35 seconds.

| Input | Rows the same | Different | Excused | Missing |
|---|---|---|---|---|
| Guava 33.4.8-jre: 615 files | 32,809 | 0 | 0 | 0 |
| Commons Lang 3.17.0: 249 files | 36,949 | 0 | 0 | 0 |
| `java.base` of JDK 21.0.5: 3,178 files | 278,762 | 8 | 1 | 0 |
| 3,000 generated files, seed 3, about one comment in ten broken | 70,137 | 472 | 0 | 0 |
| 3,000 generated files, seed 3, no broken part | 70,467 | 3 | 0 | 0 |

Tersely also gives rows that the helper does not.
They are the rows of comments that `javac` attaches to no declaration, such as those inside a method, of plain comments, and of `///` comments.

### The differences that remain

Each is a form that the grammar `tree-sitter-javadoc` reads as valid and `javac` rejects, or the reverse.
The minimal input shows the rows that differ, and the fix needs the reference syntax of `javac`.

| Input | `javac` | Tersely |
|---|---|---|
| `@see java.net.URLStreamHandler.sameFile(java.net.URL)` | the tag is text | markup |
| `@see http://example.org/a` | the tag is text | markup |
| `{@snippet` and body lines with no `:` | text | markup |
| `{@link a.B#m(C,D...))}` with a parenthesis too many | text | code |
| `{@link Foo` on a line, then `@param x y` | markup (the tag has no end) | code |
| `<a href="x` on a line, and `"` on a later line | text (the tag does not close) | markup, to the next quote, as the HTML standard has it |
| `@throws`, then `@see #x v`, then `@throws` | `@see` is markup | prose |

The 472 rows of the broken comments of the generator come from these forms and from other unclosed tags and braces.
