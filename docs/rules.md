# Rules

`tersely check` prints each finding with the ID of its rule.
`tersely rules` prints the rules of Tersely below and the rules of prose, with their severities.

## Rules of Tersely

`Banner`, `CommentedOutCode`, `Aligned`, `CppLineComment` and `ExceptionReason` are about comments in code, so they check comments only.
`LineBreak` and `LineLength` follow the width of a line: `line-length` in comments, and `markdown-line-length` in Markdown.
Markdown has no width unless `markdown-line-length` gives one, so there `LineBreak` reports each line break inside a sentence, and `LineLength` reports nothing.
The other rules check the prose of comments and of Markdown files alike.
Each one is an `error` unless `severity` changes it, except `Fragment`, a `suggestion`, and `UnusedSuppression`, a `warning`.

`Sentence` holds every comment to one form, a full sentence with a stop, also a short comment at the end of a line of code.
Other linters and style guides allow a phrase there, such as `# Compensate for border` in PEP 8.
Tersely does not, on purpose: one form in every comment is its aim.
If a project does not want that form, Tersely does not suit the project.

| Rule | Flags |
|---|---|
| `Modals` | `should`, `would`, `may`, `might`, `could` and `shall` |
| `Semicolon` | A semicolon |
| `British` | A British spelling, outside an identifier such as `snake_case` or `camelCase` |
| `SentenceLength` | A sentence of more than 25 words |
| `Ascii` | A character outside ASCII, unless it is in backticks |
| `OneSentencePerLine` | Two sentences on one line |
| `LineBreak` | A line that breaks inside a sentence before it is full (`line-length`, 120 columns by default). In Markdown without `markdown-line-length`, a line that breaks inside a sentence. A hard line break of Markdown, with two spaces or a backslash at the end of the line, is no finding |
| `LineLength` | A comment line longer than `line-length`, or a line of Markdown longer than `markdown-line-length`. The rule does not flag a line if a line break does not make it shorter, such as a line with a long URL. The rule also does not flag a line if the code before the comment reaches the limit |
| `Sentence` | A paragraph or a list item without a stop (`.`, `?`, `!` or `:`) at its end, also a comment after code. A list after a sentence that ends with a colon continues that sentence, even across a blank line. Its items need no stop, but they must all end in the same way. A comma or a semicolon at the end of an item is a way to end it, so `- a,` and `- b.` end in two ways. Text that ends with a URL needs no stop. An annotation such as `TODO:`, `TODO(name):` or `FIXME:` starts a paragraph, and the text after it needs a stop. A heading and a table cell are not sentences |
| `Fragment` | A phrase of at most `fragment-words` words, 3 by default, before a colon, or a short sentence that opens with a parenthesis or with `And`, `Or`, `But`, `Nor` or `Yet`. The first sentence of a doc comment or of a file header is no exception |
| `Banner` | A banner comment |
| `CommentedOutCode` | A comment that looks like commented-out code |
| `Aligned` | Indented comment text that continues no list item and no tag, such as a table or an indented list. No other rule reads such text, so prose in it escapes every rule. An indent marks no code: code goes in a fence or after a `$ ` or `>>>` prompt, and in a doc comment, in the code of its format. Text that `block-ignores` or `token-ignores` blanks does not count. A real table stays between `tersely: off[Aligned] <why it must be a table>` and `tersely: on` |
| `CppLineComment` | A `/* */` comment on lines of its own in C++. A `.h` file counts as C |
| `ExceptionReason` | A linter exception with no reason next to it, such as `noqa`, `NOLINT`, `pylint: disable`, `nolint`, `#nosec`, `rubocop:disable`, `istanbul ignore` or a Rust `allow` attribute |
| `Suppression` | An invalid Tersely directive. Nothing can suppress this rule |
| `UnusedSuppression` | A rule of a Tersely directive that suppresses no finding. It is a `warning` by default |

## Rules of prose

The level of a rule is its default severity.
`severity` in the configuration changes it (see [Severity and exit status](cli.md#severity-and-exit-status)).

| Rule | Level | Flags |
|---|---|---|
| `Ambiguity` | error | `and/or`, `etc.`, `e.g.`, `i.e.`, `and so on`, and `if necessary`. `if applicable` is a finding of `EmptyQualifiers` |
| `Anthropomorphism` | suggestion | Code with intentions, such as `wants to` and `knows about` |
| `Assistant` | error | Chat-assistant voice, such as `I hope this helps` |
| `Ceremony` | suggestion | Frames before the point, such as `Note that` and `Under the hood`. `Note that` and `Please note` count at the start of a sentence only |
| `Cliches` | warning | Idioms that replace a fact, such as `bite the bullet` and `back to square one`. A phrase that `Vocabulary`, `Contractions` or another rule reports is not in the list |
| `CodeName` | suggestion | A name of code outside backticks: a word with an underscore or a capital after a small letter, a `::` path or a call such as `run()`. The default `doc-valid-idents` of clippy, such as `GitHub`, `macOS`, `NaN` and `GiB`, are exceptions, and so are other product names. An exception exempts only itself, so `FreeType::load_glyph` is a finding of `load_glyph`. A project adds its own to `token-ignores`. The name that opens a Go doc comment, when the declaration after it declares that name, is no finding |
| `Contractions` | error | Contractions, such as `don't`, `it's` and `we're`. A possessive `'s` is not a contraction |
| `EmDash` | error | The em dash |
| `EmptyQualifiers` | error | Adjectives that narrow nothing, such as `the appropriate handler`, `as needed` and `if applicable` |
| `Headers` | suggestion | Headings of a template, such as `Understanding ...`, `Key Takeaways` and `Best Practices` |
| `Hedging` | suggestion | Hedges, such as `arguably` and `in most cases` |
| `Latin` | suggestion | A Latin word or a short form that English writes in full: `viz.`, `ergo`, `a.k.a` and `approx.`. The rule reads the case, so the name `ERGO` is no finding |
| `Metaphor` | error | Analogy in place of mechanism, such as `acts as a`, `think of this as` and `akin to` |
| `NeedsRationale` | warning | The fixed line `THE IMPLEMENTATION BELOW IS NON-OBVIOUS AND NEEDS A COMMENT EXPLAINING THE RATIONALE.`, which `tersely-audit` puts above code whose reason no comment gives. The line stays until a comment gives the reason or the user tells an agent to delete it, so `tersely check --select NeedsRationale --min-severity warning` lists each line that remains. A line break between its words does not hide it, but a configuration that ignores the text or lowers the severity of the rule does |
| `NegativeParallelism` | error | The pattern `It is not just X, it is Y`, with `not only X but also Y` and `less about X and more about Y`. The two halves are in one sentence, or in two sentences next to each other for `It is not a X. It is a Y` |
| `Ordinals` | warning | `firstly`, `secondly` and `thirdly` |
| `Overused` | suggestion | Words that generated text overuses, such as `robust`, `seamless` and `comprehensive` |
| `PassiveVoice` | warning | A be-verb followed by a past participle, and a get-passive such as `gets run` |
| `PhrasalVerbs` | error | Idiomatic phrasal verbs, such as `leave out` and `set up`. The message names the verb to use instead. `set it up` has a word between the verb and the particle |
| `Please` | warning | `please` and `congratulations`. `Please note` is a finding of `Ceremony` |
| `ProductCentric` | suggestion | A product that allows, enables, lets or permits a user, such as `allows you to` and `lets users` |
| `Ranges` | warning | A range with `from` or `between` and a hyphen, such as `from 1-5`. A date such as `from 1904-01-01` is no range |
| `RepeatedWord` | warning | A function word twice in a row, such as `the the` or `to` at the end of a line and `to` at the start of the next. `that that` is no finding |
| `RestatesCode` | error | Comments that repeat the code at the start of a sentence, such as `This function returns` and `Loop through the` |
| `SelfPraise` | error | Comments that rate the code, such as `for readability` and `gracefully`. `Best Practices` in a heading is a finding of `Headers` |
| `Timeless` | suggestion | `currently`, `latest` and `soon`, which date the text. `as soon as` is no finding |
| `Transitions` | suggestion | Stock connectives at the start of a sentence, such as `Moreover,` and `Ultimately,` |
| `Terms` | warning | A name that `terms` of the configuration replaces with the term of the project. Without `terms`, the rule finds nothing |
| `Tricolon` | suggestion | Three adverbs or three comparatives in a row, such as `quickly, cleanly, and reliably`. Three nouns such as `buffer, parser, and writer` are no finding |
| `VagueReasons` | error | A reason without the reason, such as `for various reasons` and `this is by design` |
| `Vocabulary` | error | Phrases that mark generated text, such as `delve`, `tapestry` and `in conclusion` |
| `Wordiness` | suggestion | A phrase with a shorter form, such as `in order to` and `due to the fact that`. The list omits short phrases that are normal in technical text, such as `it is` and `type of` |

## How Tersely reads prose

Tersely decides once which text is prose, and every rule reads that decision.

- In a code file, Tersely reads the comments, the doc comments and the docstrings.
  A comment line is not prose if it holds code, a Tersely directive, a linter exception alone, or a license line.
  A line tag, a banner and commented-out code are not prose either.
  Nor is a line that a tool writes or reads, such as `//go:generate`, `// +build`, `// falls through` or the expected output of a Go example.
  The comment right before `import "C"` in Go is C code that cgo compiles, so Tersely does not read it.
  A label after code, such as `}  // namespace x`, `#endif  // X` or the version after a pinned commit, is not prose.
  A `/* */` comment inside code is not prose.
  A fence of three backticks and a line that starts with `>>>` or `$ ` hold code.
  An indent marks no code, because no tool renders a comment as Markdown, and prose in an indent escapes every rule.
  A doc comment of a supported format is the exception: its format decides what is code.
- Tersely reads a doc comment by its format: see [Doc comment formats](configuration.md#doc-comment-formats).
- Tersely reads the prose of each comment block, and each Markdown file, as Markdown, with `comrak`, a port of `cmark-gfm`.
  A reStructuredText file first passes the reader of Sphinx docstrings, which decides its prose, and then the same reader of Markdown.
  The reader returns the blocks, the sentences of each block and its lists.
  A block is a paragraph, a list item, a quote, a heading or a table cell.
  The alt text of an image and each value of the front matter are blocks too.
  Every rule reads these blocks, so all of them read the same text with the same structure.
- Code, math such as `$x_1$` and URLs are not prose, and Tersely fills them with `*` in a block.
  Tersely drops the address of a link, the delimiters of emphasis and HTML from a block.
  The text in double quotes is prose, so put an example phrase in backticks.
  In front matter, each string value, such as `title` or `description`, is prose, and the keys are not.
  A pair of angle brackets that looks like a tag is HTML, so Tersely drops `<T>` from the text of `Vec<T> is generic`.
- Tersely reads the text of an HTML block as plain text, as a browser shows it, because CommonMark reads no Markdown inside it.
  So `*x*` stays as typed, and an entity such as `&amp;` is its character.
  A block element (`p`, `div`, `table` and the like) ends a block, and an inline element (`a`, `b`, `span`, `br` and the like) does not.
  `li`, `blockquote`, `th`, `td` and `h1` to `h6` give a list item, a quote, a table header, a table cell and a heading.
  The `alt` attribute of an `img` is a block.
  `code`, `kbd`, `samp` and `tt` hold code, which Tersely fills with `*`.
  `script`, `style`, `pre`, `textarea`, `template`, `svg` and `math` are no prose, and so are a comment, a processing instruction, a declaration and a CDATA section.
- Tersely reads a Markdown file as CommonMark with the extensions of GFM: tables, strikethrough, autolinks and task lists.
  So it reads a line of another dialect as a paragraph.
  An example is the first line of an admonition of mkdocs, such as `!!! note "Read this first"`.
  Name such lines in `token-ignores`, such as `'^[!?]{3}\+? .*'` for the admonitions of mkdocs.
- The rules of sentences read paragraphs, list items and quotes, with the sentences as Tersely splits them.
  A stop with no space after it, such as in `os.Exit`, does not end a sentence.
  A stop after `et al.`, `ch.`, `cf.` or `vs.` does not end one either.
  So `LineBreak` and its fix also end a sentence at a line that ends with `.`, `?` or `!`.
  They skip a paragraph that does not end with a stop, which `Sentence` reports.
  A list continues the paragraph right before it.
- Each character of a block keeps its place in the source, so a finding has the path, the line and the column of the source.
  The rule ID of a rule of prose is its name, such as `PhrasalVerbs`.
