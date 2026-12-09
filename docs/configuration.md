# Configuration

This page describes which files Tersely reads and the settings of a project.

## Files that Tersely reads

Tersely reads the comments of code files, and the whole text of Markdown files (`*.md`, `*.markdown`) and of reStructuredText files (`*.rst`).
The rules of prose apply to a `*.rst` file as they apply to a Markdown file.
`--fix` and `--same-structure` do not change a `*.rst` file.
In a code file, it reads only the comments, docstrings and doc comments, never the code or its strings.

| Kind | Files |
|---|---|
| C and C++ | `*.c`, `*.h`, `*.cpp`, `*.cc`, `*.cxx`, `*.hpp`, `*.hh`, `*.hxx` |
| Rust, Go, Zig | `*.rs`, `*.go`, `*.zig` |
| Python | `*.py`, with docstrings |
| JavaScript and TypeScript | `*.js`, `*.mjs`, `*.cjs`, `*.jsx`, `*.ts`, `*.mts`, `*.cts`, `*.tsx`, `*.svelte` |
| JVM and .NET | `*.java`, `*.kt`, `*.kts`, `*.scala`, `*.cs` |
| Other languages | `*.swift`, `*.dart`, `*.rb`, `*.lua`, `*.jl`, `*.sql`, `*.sh`, `*.bash`, `*.zsh` |
| Styles | `*.css`, `*.scss` |
| Configuration | `*.toml`, `*.yml`, `*.yaml`, `*.jsonc`, `.vscode/*.json`, `.devcontainer/devcontainer.json`, `CMakeLists.txt`, `Dockerfile`, `*.Containerfile`, `.clang-format`, `.clang-tidy`, `.clangd` |
| Ignore lists | `.gitignore`, `.dockerignore`, `.prettierignore`, `.vscodeignore`, `_headers` |
| TeX | `*.tex`, only its `%` comments |

A name in this table matches in any folder, so `sub/.gitignore` and `app/.vscode/settings.json` count.

`extensions` in the configuration reads another extension as one of these (see [Settings](#settings)).

## Doc comment formats

Tersely reads a doc comment by the format of its doc tool, apart from the rules for other comments.
The markup of the format is not prose, and each description of the format is prose.
The format decides what is code.
So the rules of a comment for a fence and for `>>>` and `$ ` do not apply.
An indent marks code where the format says so.

| Format | Setting |
|---|---|
| Python docstrings in the Google style, as Sphinx napoleon reads them | `docstring-style = "google"`, the default |
| Python docstrings in the NumPy style, as napoleon reads them | `docstring-style = "numpy"` |
| Python docstrings in the Sphinx style, as docutils and the Python domain of Sphinx read them | `docstring-style = "sphinx"` |
| JSDoc 4 in the `/** */` comments of JavaScript files, with HTML descriptions | `js-doc-style = "jsdoc"`, the default |
| JSDoc 4 with its `markdown` plugin in the `/** */` comments of JavaScript files | `js-doc-style = "jsdoc-markdown"` |
| TypeDoc in the `/** */` comments of TypeScript files | None |
| rustdoc in the `///`, `//!`, `/** */` and `/*! */` comments of Rust files | None |
| Go doc in the `//` comment right before a package clause, an import or a top-level declaration of a Go file | None |
| Go doc in the `/* */` comment right before a package clause, an import or a top-level declaration of a Go file | None |
| Dart doc in the `///` and `/** */` comments of Dart files | None |
| Swift markup in the `///` and `/** */` comments of Swift files | None |
| C# XML documentation in the `///` comments of C# files | None |
| C# XML documentation in the `/** */` comments of C# files | None |
| Doxygen in the `///`, `//!`, `/** */` and `/*! */` comments of C and C++ files | None |
| Javadoc in the `/** */` comments of Java files | None |
| The Markdown doc comments of Java (JEP 467) in the `///` comments of Java files | None |
| KDoc in the `/** */` comments of Kotlin files | None |
| Scaladoc in the `/** */` comments of Scala files, in the Markdown of Scala 3 | `scaladoc-style = "markdown"`, the default |
| Scaladoc in the `/** */` comments of Scala files, in the wiki syntax of Scala 2 | `scaladoc-style = "wiki"` |
| YARD 0.9.46 in the `#` comments of Ruby files, with its own `HybridMarkdown` for `--markup rdoc` and `--markup markdown` | `ruby-doc-style = "yard"`, the default |
| YARD with the `rdoc` library, as with `--markup-provider rdoc` or YARD before 0.9.40 | `ruby-doc-style = "yard-rdoc"` |
| YARD with a CommonMark provider, as with `--markup-provider commonmarker` | `ruby-doc-style = "yard-markdown"` |
| LuaCATS annotations (LuaLS, EmmyLua) in the `---` comments of Lua files | `lua-doc-style = "luacats"`, the default |
| LDoc in the `---` comments of Lua files | `lua-doc-style = "ldoc"` |
| LDoc with `format = 'markdown'` in its `config.ld`, which `markdown.lua` renders | `lua-doc-style = "ldoc-markdown"` |
| LDoc with `format = 'commonmark'` in its `config.ld` | `lua-doc-style = "ldoc-commonmark"` |

Tersely does not support the other doc comment formats yet, such as these:

- the doc comments of Zig
- JSDoc in Svelte files

It reads them as comments (see `line-tags` and `paragraph-tags` for their tags).
Tersely never guesses the style of a Python docstring.

In JavaScript, Tersely reads a `/** */` comment in `.js`, `.mjs`, `.cjs` and `.jsx` files as JSDoc 4 does.
The project names its style with `js-doc-style`: `"jsdoc"` (the default) or `"jsdoc-markdown"`.
A tag starts at each line that opens with `@` and a character, and it ends at the next such line.

- The text before the first tag is the description.
  In the style `"jsdoc"`, the default template of JSDoc inserts it as HTML, so only a `<pre>` element is code.
  In the style `"jsdoc-markdown"`, the plugin `markdown` of JSDoc reads the descriptions of `@description`, `@param`, `@property`, `@returns` and `@throws` as Markdown with `markdown-it`.
  Tersely reads them with `pulldown-cmark` and the options of `markdown-it`.
  A fence, an indented block and a link definition are not prose there.
- The head of `@param`, `@property`, `@returns`, `@throws` and `@yields` is not prose.
  The head is the type in braces, which can nest and take many lines.
  It is also the name (`url`, `[mode="fast"]`, `options.name`) and the dash after it.
  The type can stand after the name, as JSDoc finds it.
- The description after the head is prose, and an inline tag such as `{@link Name}` stays in it.
- The text of `@description`, `@summary`, `@deprecated` and `@todo` is prose.
  The text of every other tag is a name, a type or a value, and it is not prose.
  Such a tag is `@since`, `@version`, `@date`, `@author`, `@copyright`, `@see`, `@memberof`, `@typedef`, `@type`, `@template`, or a custom tag such as `@category`.
- The text of `@example` is code up to the next tag.
- A tag line starts a tag also in a fence, because JSDoc has no rule for a fence.
- A tag of the project (see `line-tags` and `paragraph-tags`) goes to the rules of comments.

In TypeScript, Tersely reads a `/** */` comment in `.ts`, `.mts`, `.cts` and `.tsx` files as TypeDoc does.
It follows the lexer and the parser of TypeDoc, and it reads the Markdown with `pulldown-cmark` and the options of `markdown-it`.

- The text before the first block tag is the summary, and it is Markdown.
  A fence, an indented block and a link definition are not prose.
- A fence opens with three backticks or more at the start of a line.
  It ends at the next run of as many backticks, and a fence that never ends takes the rest of the comment.
  A tag line in it starts no tag.
- A block tag starts at a line that opens with `@` and a word.
  A modifier tag such as `@internal`, `@beta` or `@public` is no block tag, and the text after it stays in the block before it.
  The text after a tag that TypeDoc does not know is prose.
- The type in braces after a tag is not prose.
  The head of `@param`, `@typeParam`, `@property` and `@template` also has the name and the dash after it.
- The text of `@since`, `@version`, `@date`, `@author`, `@copyright`, `@see`, `@sa`, `@category`, `@group`, `@type` and `@satisfies` is not prose.
- The text of `@example` is code, as TypeDoc takes it.
  When the text has a fence, its first line is the name of the example and the rest is Markdown.
- The text of `@default` and `@defaultValue` is code, unless it has inline code or an inline tag.
- A tag of the project (see `line-tags` and `paragraph-tags`) goes to the rules of comments.

In rustdoc, Tersely reads the comment as rustdoc does.
It removes the indent that all lines share, as `unindent_doc_fragments` does.
It parses the text with `pulldown-cmark`, the parser of rustdoc, and the extensions of `main_body_opts`.

- A fenced block and an indented block are code where the block structure of CommonMark puts them.
  Such a place is a list item, a quote or the line after a heading.
  A line that continues a paragraph, a line in an HTML block and a line of a table are no code.
- A link definition, such as `[Name]: crate::Name`, is markup.
- An indented line that is no code is prose.
- A tag of the project has no rule here, because rustdoc has no tags: such a line at an indent of four columns is code.

In Dart doc, Tersely reads the comment as dartdoc does.
It parses the text with `pulldown-cmark`, with the tables, strikethrough and quote tags that dartdoc adds to `package:markdown`.
The first line loses its indent, because dartdoc trims the text.

- A fenced block and an indented block are code where the block structure of CommonMark puts them.
  A line that continues a paragraph or a list item, a line in an HTML block and a line of a table are no code.
- A link definition, such as `[Name]: crate::Name`, is markup.
- An indented line that is no code is prose.
- A directive in braces, such as `{@template name}`, `{@macro name}` or `{@category name}`, is markup.
  The body of `{@tool}` and of `{@inject-html}` is code, and the parser does not read it.
- The name in a reference such as `[Client.send]` is code.

In Go doc, as `go/doc/comment` reads it, a comment is a doc comment if a declaration follows it right away.
The declaration is a package clause, an import or a top-level declaration.
A `//` comment and a `/* */` comment on adjacent lines are one doc comment.
Tersely reads the text as `go/ast` does (`CommentGroup.Text`), and then as `Parser.Parse` does:

- A directive line such as `//go:noinline` is markup, and it is no text of the comment.
- Tersely removes the indent of spaces and tabs that all lines share.
  An indented span is then a list if it starts with a bullet or a number, and code otherwise, with any indent.
- A line that ends in `{` or `\`, with indented lines after it, is the first line of code.
  A `}` after code joins it.
  Unindented list items that an indented line follows are one list.
- A paragraph of link definitions, such as `[Text]: https://example.com`, is markup.
  The schemes are `file`, `ftp`, `gopher`, `http`, `https`, `mailto` and `nntp`.
  A paragraph with one other line is prose.
- The name in a doc link such as `[Client]` or `[http.Client]` is code.
- A `# Heading` is a heading.
  So is a line that stands alone between blank lines, with an unindented line after the second one.
  It starts with a capital letter and ends in a letter or a digit.
  It holds none of the symbols that `isOldHeading` lists, such as `;`, `:`, `!` and `?`.
- `CommentGroup.Text` keeps the lines of a `/* */` comment as they are.
  Text can follow `/*` on its line, and the comment can have more lines.
  Then the first line starts with a space that the other lines lack, so it is code.
  The stars that border the lines are text, so a comment of ` * text` lines is one paragraph.

The name that opens a Go doc comment is no finding of `CodeName` when the declaration on the next line declares that name.

In a Go file that ends in `_test.go`, the last comment in the body of an example function (`func ExampleName()`) can be the output.
It is code when its text starts with `Output:` or `Unordered output:`, in any case.

In a cgo file, the comment right above `import "C"` is code.
It is the comment of the import.
It is the comment of the declaration instead when the import is the only one and has no comment of its own.

In Swift markup, Tersely reads the comment as `DocC` reads it.
It cuts the markers as the Swift compiler does and takes the least indent off the lines.
It reads block directives and Doxygen commands first, then Markdown.
It parses the Markdown with `comrak`, a port of cmark-gfm, and the extensions of swift-markdown: tables, strikethrough and task lists.
A fence and an indented block are code where cmark-gfm puts them.
A link definition is markup, and cmark-gfm takes it out of the tree.

- The head of a callout, such as `- Parameter url:`, `- Returns:` or `- Note:`, is not prose, and its description is.
  The callouts are the tags of `TaggedListItemExtractor` in swift-docc, and they hold only in an item of a top-level bullet list.
  The first word of `- Returns the page:` makes it a `Returns` callout.
  `- See:` and `- Return:` are no callouts.
- Each `- name:` item under `- Parameters:` is a parameter, and its description is prose.
- The text before the first colon of a block quote, such as `> Note:`, is the kind of an aside, and it is not prose.
- A line that starts with `@` and a name, such as `@Metadata {`, is a block directive, and its whole line is markup.
- `\param x`, `\returns` and the other Doxygen commands of swift-markdown are markup, and their text is prose.

In C# XML documentation, Tersely reads the comment as XML the way Roslyn does.
The tags, their attributes, the XML comments, the processing instructions and the delimiters of a CDATA section are markup.
The text inside the elements is prose.

- `<c>` is inline code, and so is the name in `<see cref="X"/>`, `<paramref name="x"/>` and `<typeparamref name="T"/>`.
- The text of `<see href="URL">text</see>` is prose.
- The text inside `<code>` is code, and so is a CDATA section inside it.
  Code in a line with prose is inline code.
- An entity in prose is the character that it names: `&lt;`, `&#60;` and `&#x3C;` are all `<`.
- A line that holds only `<seealso>`, `<inheritdoc>`, `<include>` or `<completionlist>` tags is markup.
- Roslyn parses a comment that is not well-formed XML too, and Tersely follows its rules.
  An end tag closes the innermost open element whatever its name is.
  A `<` that starts no valid tag, such as the `<` of `a < b` or of `List<int>`, starts a tag.
  That tag runs to the next `>`, to the next `<`, or to the end of the comment.
  Write `&lt;` for such a `<`.
- A `/** */` comment holds the same tags, and Tersely drops the stars that border its lines, as the C# specification does.

In YARD, Tersely reads a block of `#` comments in `.rb` files as a doc comment if YARD documents the statement below it.
The statement starts on the next line, or on the line after a blank line.
YARD documents `def` (also after `private`, `protected`, `public`, `module_function`, `private_class_method` and `public_class_method`), `class`, `module`, `attr_*`, `alias`, `alias_method`, a constant, and a class variable.
It documents a call such as `property :name` if the comment opens with `##` or holds a `@method`, `@attribute`, `@overload`, `@visibility`, `@scope` or `@return` tag.
`A ||= 1`, `class << self`, `alias $a $b` and `private attr_reader :a` document nothing.
A block with a directive such as `@!group` or `@!method` is a doc comment too, because YARD runs the directives of every comment.
A comment whose last line is `#-` is no doc comment.
Lines of `#` and `##` make one block.
A shebang, an encoding line and a `frozen_string_literal` line at the start of a file are markup, because YARD takes them for no comment.
Tersely reads any other block as a comment.

- The head of a tag is not prose.
  The head is the types in brackets (`[String, nil]`, which can nest), and the name, in either order: `name [Type]` or `[Type] name`.
  The head of `@option` also holds the key (`:key`) and the default (`(true)`).
- The description after the head is prose, and so are the indented lines below the tag.
  `@since`, `@version`, `@author`, `@see`, `@api` and `@private` hold a version, a name, a reference or a label.
  So the whole tag is markup, though YARD shows its text.
- YARD drops a tag that has an unknown name, or a head that it cannot read (`@return Foo[Bar] text`).
  It drops a tag whose text is `(see Name)` too.
  Every row of such a tag is markup, and so is a docstring that opens with `(see Name)`.
  A tag of the project (see `line-tags` and `paragraph-tags`) goes to the rules of comments instead.
- The body of `@example` and of `@!parse` is code, and the title of `@example` is prose, which Tersely checks as a heading.
- The first line of `@overload`, `@!attribute`, `@!method` and `@!macro` is markup, and the indented body below it is a docstring of its own.
- Tersely reads a link `{Name}` as code, and `{Name text}` as its text.
  `\{Name}` and `!{Name}` are text.
  It reads a word between plus signs (`+code+`) as code.
- The project names the YARD setup with `ruby-doc-style`.
  Tersely does not read `.yardopts`.
  `"yard"` (the default) is YARD 0.9.46 as it is: `HybridMarkdown`, the formatter of YARD, reads `--markup rdoc` and `--markup markdown` alike.
  `"yard-rdoc"` is YARD with the `rdoc` library as the provider.
  That is `--markup-provider rdoc`, or YARD before 0.9.40.
  `"yard-markdown"` is YARD with a CommonMark provider such as `commonmarker`, which `--markup-provider` names.
- In `"yard"`, a row is code in these cases.
  It is in a fence, or it starts a block with four columns of indent, or two columns after a blank row.
  A line that ends with a colon makes the indented rows below it code, and so does a row `!!!lang`.
  A row of a paragraph never starts code, and no indent makes code in the body of a label (`term::`).
  Tersely reads the text of a list item again, with the indent of its content removed.
- In `"yard"`, a row with `=`, a row under which `===` or `---` stands, and a Markdown heading are titles.
  A row `term::` is a label, and a row `[ref]: url` is syntax.
  A table, an HTML block and a blockquote keep their text.
- In `"yard-rdoc"`, a line that starts right of the paragraph or the list item above it is code, even without a blank line before it.
  YARD strips the first line of a docstring and not the lines below it.
  So a docstring with one space of indent on every line has code from its second line.
  A tag loses the indent of its first line below the tag, so a deeper line of its description is code.
  A list item (`*`, `-`, `1.`, `a.`, `[label]` or `label::`) sets the indent of its text.
  A tab is text, not an indent, and a fence is text.
- In `"yard-markdown"`, Tersely parses the text of the docstring and of each tag with `pulldown-cmark` and the tables of GFM.
  A fence and an indented block are code where CommonMark puts them.

In Lua, the project names its style with `lua-doc-style`: `"luacats"` (the default), `"ldoc"`, `"ldoc-markdown"` or `"ldoc-commonmark"`.
Tersely reads a block of comments in `.lua` files that starts with `---` by that style, and reads any other block as a comment.
It never guesses the style from the block.

In LuaCATS, a block is a doc comment if it holds an annotation: `---@` or `--- @`, then a name that LuaLS reads.
An annotation after code on its line counts too.
A line of `---` alone is an empty line, and the `--` lines below the block are descriptions, as LuaLS binds them.

- Tersely splits an annotation as the parser of LuaLS does.
  The head is the text that the parser reads.
  That is the name of the annotation and what its tag takes.
  A tag takes, for example, a parameter name and its type, or a class name with its parents.
  A type that is open at the end of its line, such as `{` or `fun(`, continues in the next `---` line, as in LuaLS.
  The head is not prose.
- The text after the head is prose, without the `@`, `#` or `--` that can open it.
  This holds for `@deprecated`, `@async`, `@nodiscard`, `@private`, `@protected`, `@public` and `@package` too.
  A comment that is one string in quotes loses both quotes.
  LuaLS shows no text after a type of many lines.
  It shows none after the type of an `@alias` or `@field` that has `---|` lines either.
  So that text is markup.
- A `---|` line after a type is a value of the type: it is markup, and the comment after it is prose.
  LuaLS reads these lines after the type of any annotation, and plain lines can stand between them.
- The line of an annotation that LuaLS does not read is markup.
  That is an unknown name, a name with `.` in it, or a tag that lacks its name or its type, such as `@field x`.
  So is the line of `@source`, and the text after `@see` and `@version`, because their values are a reference and a version.
  An unknown `@foo` is markup only when `@` follows the dashes at once.
  LuaLS shows `--- @foo` with a space as a description, and so does Tersely.
- LuaLS shows the descriptions as Markdown, and cuts one dash from each line.
  So a fenced block, and four spaces after the dashes with a blank line before, are code.
  A line after `@param` or `@return` with a description starts a new paragraph in LuaLS.
  So a line of four spaces or more there is code.

In LDoc, a block is a doc comment if its first line starts with `---`, as LDoc reads it.
A line of dashes alone opens a doc comment too.
A first line with a later `--`, such as `--- text ---`, does not.
Neither does a block that follows a line of comment.
LDoc reads the run of comment lines as one comment, and its first line decides.
The lines below the first line belong to the block, whatever the run of dashes that they start with.
A line of `---` alone is an empty line.

- The head of a tag is not prose: the name of `@param` and `@field`, and the type and the name of `@tparam` and `@tfield`.
  The short forms of `@tparam`, such as `@string`, `@int` and `@bool`, take the name alone.
- The description after the head is prose.
  So is the text of `@return`, `@treturn` after its type, `@error`, `@raise`, `@summary`, `@description`, `@todo`, `@warning` and `@fixme`.
- The value of every other tag, up to the next tag, is markup.
  LDoc shows the value of `@author`, `@copyright`, `@release` and `@license`, but a name or a version is no sentence.
  LDoc keeps the name of `@see`, `@module`, `@function`, `@section` and `@within`, and keeps no value for `@local`.
  It drops the value of a tag that it does not know.
  A project that defines tags in its `config.ld` lists them in `line-tags` and `paragraph-tags`.
- The text of `@usage`, up to the next tag, is code.
  Under `"ldoc"`, LDoc shows all other text as it is, because its default `format` is plain.
  So no fence and no indent marks code, and the text before the first tag is prose.
- Tersely reads a reference `@{name}` as code, and `@{name|text}` as its text.

Set `"ldoc-markdown"` when the `config.ld` of the project sets `format` to `markdown`, and `"ldoc-commonmark"` when it sets `commonmark`.
Tersely does not read the `config.ld`, so the setting must agree with it.
Tersely has no setting for the formats `discount` and `lunamark`.
Everything else is as in `"ldoc"`, but LDoc then hands each text to its Markdown formatter, and Tersely reads that text as Markdown:

- The summary, the description and the text of `@param`, `@return` and the other tags that LDoc shows are Markdown, each text on its own.
  LDoc keeps the space after `--`, so four spaces after `--` make an indented block.
- A comment with `@module`, `@script`, `@classmod`, `@submodule`, `@topic`, `@example` or `@file` is a module.
  There LDoc reads a block indented by four columns (a tab is four) as code at any line, even right after a paragraph.
  The block spans the lines until the next line without an indent.
  A fence there is code when it starts at the first column of the text, which `--` followed by a space does not give.
  The formatter reads that fence.
- Under `"ldoc-markdown"`, Tersely follows `markdown.lua`, the formatter that LDoc uses for `markdown`, which is Markdown of Gruber and no CommonMark.
  A line indented by four columns is code at any place, also right after a line of text.
  A fence of backticks is no code, because `markdown.lua` has no fence, and a line in it is code only if it is indented.
  A list item holds the indented lines below it, and a deeper indent in a list with a blank line is code.
  A `<pre>` block that starts a line is code, and a link definition (`[id]: url`) is markup.
- Under `"ldoc-commonmark"`, Tersely parses the text with `pulldown-cmark`.
  A fence, and an indented block after a blank line, are code, and an indented line right after a paragraph continues it.

In these formats, Tersely reads the tags of the project (`line-tags` and `paragraph-tags`) on top of the format.
In a tag of LuaCATS, a fenced block is code too.

In Doxygen, Tersely reads the comments of `.c`, `.h`, `.cpp`, `.hpp`, `.cc`, `.cxx`, `.hh` and `.hxx` files that start with `///`, `//!`, `/**` or `/*!`.
It reads the commands with a port of the comment parser of Clang, and the Markdown of the paragraphs with a Markdown parser:

- Doxygen reads `@` and `\` alike, and so does Tersely.
  A command that starts a block ends the paragraph before it, and a blank row ends a paragraph.
- A block command is markup with its words, and its paragraph is prose.
  The words are the name of `@param` (with a direction, as in `@param[in]`) and of `@tparam`.
  They are the value of `@retval` and the type of `@throw`, `@throws` and `@exception` too.
  Other commands, such as `@brief`, `@return`, `@note`, `@warning` and `@todo`, take no word.
- A command whose paragraph is a version, a date, a name or a reference is markup, with all rows of the paragraph.
  These are `@see`, `@sa`, `@since`, `@version`, `@date`, `@author`, `@authors`, `@copyright` and a few more.
- The title of `@section`, `@subsection`, `@subsubsection`, `@paragraph`, `@page`, `@defgroup`, `@mainpage` and `@par` is prose.
  The rules read it as a Markdown heading (`# Title`), so it needs no stop, and the label before it is markup.
- The rest of the row of another command that takes a line is markup, as in `@file`, `@ingroup`, `@include` and `@cond`.
  The declaration of `@fn` and `@var` is code.
- A command that the table of Clang lacks is a word of the text, with `@` or with `\`.
  A project declares its own commands, which play the role of the `ALIASES` of Doxygen, with `line-tags` and `paragraph-tags`.
  A tag of the project wins over a command of the table with the same name.
- The text between `@code` and `@endcode` (also `@code{.py}`) is code.
  So is the text of `\verbatim`, `\dot`, `\msc`, `\startuml`, `\htmlonly` and the other blocks that Doxygen shows as they are, and a formula, `\f$ ... \f$`.
  An end command closes the block of its own begin command and its own marker.
- A command inside a row of prose stays in the row.
  The word after `\c` and `\p`, and the name after `\ref`, is code.
  The escapes `\@`, `\\` and `\&` are the character after the backslash.
  The text of a link, as in `\ref name "text"`, stays prose.
- An HTML tag is markup, so a row of tags only is markup, and the text around a tag is prose.
- The Markdown of Doxygen gives the code and the link definitions.
  A fence is code.
  A row after a blank row is indented code when its column is 4 beyond the column of the row before the blank row.
  This differs from CommonMark, which counts from the margin.
  A link definition is markup.

In Javadoc, Tersely reads the `/**` comments of `.java` files.
The grammar `tree-sitter-javadoc` reads the tags, and the rules of HTML read the text between them.
The comment loses the white space and the first run of stars at the start of each line, and the stars before the closing slash.
Javadoc ignores the indent of a line, so no indent marks code.
A block tag starts at an `@` that opens a line, wherever that line is, also inside `<pre>`.
`@@` and `@*` at the start of a line are the characters `@` and `*`, and `*@/` is `*/`.
The five predefined entities and the numeric character references, such as `&lt;` and `&#92;`, are the character that they name.
An inline tag, an HTML tag and an HTML comment can span several lines.

- A block tag that starts a line is markup.
  The text after `@return`, `@deprecated`, `@apiNote`, `@implSpec`, `@implNote`, `@serialData` and `@serial` is prose.
  The reference or the name after `@param`, `@throws`, `@exception`, `@provides` and `@uses` is markup, and so are the name and the type after `@serialField`.
  The text after them is prose.
  The whole of `@see`, `@since`, `@author`, `@version`, `@hidden`, `@spec` and `@serial include` is markup.
  Their value is a version, a name or a reference (ADR 22).
  The first line of any other block tag is markup, and its other lines are prose.
  A tag with no name, or with a name that is no name, such as `@param` alone or `@throws {@code Foo}`, is text.
- `{@code}` shows its text as it is, so it is code, and so is the body of `{@snippet}`.
  The attributes of `{@snippet}` are markup.
  The target of `{@link}` and `{@linkplain}` names code, so it is code, unless the link has a label.
  The label of a link is a text that the author wrote, so it is prose.
  `{@value}` and `{@systemProperty}` show a name, so they are code, and so is `<code>`.
  `{@literal}` shows its text as text, so it is prose.
  The term of `{@index}` and the text of `{@summary}` and `{@return}` are prose.
  `{@inheritDoc}` and `{@docRoot}` are markup.
  The name of an inline tag is case sensitive, so `{@Code x}` is a tag that Javadoc does not know, and its text is prose.
- `<pre>` ... `</pre>` is code.
  An HTML tag, such as `<p>`, `<b>` or `<a href>`, is markup, and so is an HTML comment.
  Any name is an element, so `<section>` and `<T>` are markup.
  A line of HTML with no text, such as `<ul>`, and a line of a table are markup.
  A heading on one line, `<h1>` to `<h6>`, is a Markdown heading for the rules, as in Doxygen, Go and Scaladoc.
  An element of a block, such as `<p>`, `<li>` and `<section>`, starts a new paragraph.
  The elements of a block are the flow elements of the HTML standard that show as blocks, and the parts of a table.

In the `///` comments of `.java` files (JEP 467), Tersely reads CommonMark with the tags of Javadoc.
The comment loses the indent that all its lines share.
A line that opens with `@` outside code starts a block tag.
`pulldown-cmark` parses the text before the first tag, and the text of each tag, each as a part of its own.

- A block tag that starts a line is markup, and its text is prose, as in a `/** */` comment.
  A tag is no tag in code.
- Fenced code and code indented by four spaces after a blank line are code.
  `{@code}`, `{@literal}`, `{@snippet}` and `<pre>` are code too.
  A line that starts with `>>>` or `$ ` is prose.
- A link to a program element, such as `[Map]`, `[String#chars()]`, `[#size()]` or `[java.base/]`, is code.
  The text of `[text][Name]` is prose.
  A link with an address, `[text](url)`, and a link definition are Markdown.
- Tersely reads the inline tags and the HTML as in a `/** */` comment.

In KDoc, Tersely reads the `/**` comments of `.kt` and `.kts` files as Dokka does.
It parses the text of the description and of each block tag with `pulldown-cmark`.
The extensions are the tables, strikethrough and task lists of the GFM flavor of Dokka.

- A block tag that starts a line is markup.
  The text after `@return`, `@constructor` and `@receiver` is prose.
  The first word after `@param`, `@property`, `@throws`, `@exception` and `@see` is markup.
  It names the parameter, the property, the exception or the link target, and the text after it is prose.
  The text after `@param[name]` is prose.
  The line of any other block tag, such as `@sample`, `@author`, `@since` and `@suppress`, is markup.
- A link to a name, `[Name]`, is code.
  The text of `[text][Name]` is prose.
  A link with an address, `[text](url)`, is Markdown.
- A fenced block and an indented block are code where the block structure of CommonMark puts them.
  A line that continues a paragraph or a list item, a line in an HTML block and a line of a table are no code.
  An `@` inside a fenced block starts no tag.
- A link definition is markup, and an indented line that is no code is prose.
  A line that starts with `>>>` or `$ ` is prose.

In Scala, the project names its style with `scaladoc-style`: `"markdown"` (the default) or `"wiki"`.
`"markdown"` is the default syntax of Scala 3 Scaladoc.
`"wiki"` is the syntax of Scala 2 Scaladoc, and of Scala 3 with `-comment-syntax wiki`.
Tersely never guesses the style from a comment.
Tersely reads the `/**` comments of `.scala` files by that style.
Both styles share these rules, which come from the cleaner and the pre-parser of the tool:

- A block tag that starts a line, at any indent, is markup, except in code.
  The text after `@return`, `@note`, `@example`, `@todo`, `@deprecated`, `@constructor` and `@shortDescription` is prose.
  The value of `@author`, `@version`, `@since` and `@see` is a name, a version or a reference, and Tersely reads it as markup in every format.
  The first word after `@param`, `@tparam`, `@throws` and `@groupdesc` is markup.
  It names the parameter, the type, the exception or the group, and the text after it is prose.
  The line of any other block tag, such as `@group`, `@groupname`, `@groupprio`, `@hideImplicitConversion`, `@define` and `@usecase`, is markup.
  Their value is an identifier, a number or a label, or the tool takes the tag out of the text.
- The tool parses the body before the first tag and the text of each tag on their own.
  The empty lines of a tag are no paragraph break.
- The tool removes the star and the blanks after it from each line, and a line without a star keeps its indent.
- `{{{ }}}`, `<pre>`, `{@code}` and `{@literal}` are code.
- The name in `[[Name]]` and in `{@link Name}` is code.
  The text of `[[Name text]]` is prose.
- A variable of `@define`, such as `$coll` or `${coll}`, is code.
- The tool drops an HTML tag that it does not keep.
  It writes a paragraph break for `<p>`, `<div>`, `<li>` and the headings.
  A line that holds no text after them is markup.

In the Markdown style, as Scala 3 reads it with flexmark:

- The tool removes the star and two blanks, so code indented by four spaces needs six blanks after the star.
- Fenced code and code indented by four spaces after a blank line are code.
- A link definition, `[name]: address`, is markup.
- A title of the wiki syntax, `= Title =`, is text.

In the wiki style, as `WikiParser` of Scala 2 reads it:

- The tool removes the star and one blank.
- A fence and an indent are text, because the wiki syntax has no such code.
- A title, `= Title =`, is a heading, and a line of dashes is markup.
- Bold (`'''`), italic (`''`), underline (`__`), subscript (`,,`) and superscript (`^`) mark text and are no prose.

Tersely reads a Python docstring as its doc tools read it.
Sphinx expands the tabs to 8 columns and removes the indent that the lines share (`prepare_docstring`).
In the `google` and the `numpy` style, napoleon turns the docstring into `reStructuredText`.
Docutils reads the result in every style.

In every style of a Python docstring, as docutils reads `reStructuredText`:

- A construct starts only where docutils starts it.
  That is the first line of a block, or the first line of the body of a field, a directive, an item or a quote.
  A field marker, a title, a term and `>>>` in the middle of a paragraph are text.
- A doctest is code.
  It is `>>>`, then a space or the end of the line, and the lines to the next blank line.
- The block that follows a paragraph that ends with `::` is code, and the `::` is no text.
  A block of lines that start with the same punctuation mark is code too.
  A `::` after a backslash is text.
- A title with its underline or overline is a heading, not a sentence.
  The title is prose, and Tersely reads it as a Markdown heading.
  So is the text of `.. rubric::`, also the rubric that napoleon makes of a section header such as `Example:` or `Notes`.
  The underline and the overline are markup, and so is a transition (a line of four punctuation marks or more).
  A title and a transition follow the rules of docutils for their length.
- A table is markup, because its rows are data.
- The option of an option list and the bar of a line block are markup, and the description after them is prose.
- A footnote or a citation has a label that is markup and a body that is prose.
  A comment, a hyperlink target and an anonymous target are markup.
  The text of a `replace` substitution is prose.
- Tersely reads a directive by the signature of its class, as docutils does.
  Its argument is the rows up to the first blank line, and its options come after the argument.
  A directive with an unknown option, with too many arguments or with no content that it needs is an error.
  Tersely reads the block of such a directive as markup.
  The argument is markup, and the content is prose.
  The argument of `rubric`, `admonition`, `topic`, `sidebar`, `centered`, `contents`, `table`, `list-table` and `csv-table` is a title, so it is prose.
  After the version of `versionadded`, `versionchanged`, `deprecated` and `versionremoved`, and of their names with a hyphen, the explanation is prose.
  The options are markup.
  The body of `code`, `code-block`, `sourcecode`, `doctest`, `testcode`, `testoutput`, `testsetup`, `testcleanup`, `math`, `raw`, `parsed-literal`, `csv-table`, `productionlist`, `graphviz`, `graph` and `digraph` is code.
  The body of `toctree`, `autosummary`, `meta`, `date`, `role` and `replace` is markup.
  A directive that Tersely does not know, such as one of an extension of Sphinx, takes any argument and any option.
- A line that starts a paragraph and has an indented line right below it is the term of a definition list.
  The term is not prose, and the indented text under it is.
- A field, such as `:param url:`, has a marker that is not prose, and the description after the marker, with its indented continuation, is prose.
  The Python domain of Sphinx turns the content of `:type x:`, `:paramtype x:`, `:vartype x:` and `:rtype:` into references and removes the fields `:meta:` and `:meta name:`.
  So these fields are no prose at the top of the docstring and in the body of a Python object directive.
- A role, such as `:class:` before or after a span in backticks, is markup.
  The role needs a space or an opener before it, and its name is a word, as in docutils.
- A list item keeps its marker in the row, and docutils reads the text of the item as a body of its own.

In the `google` style, as napoleon reads it:

- A section header, such as `Args:`, `Returns:`, `Raises:` or `Note:`, is not prose if indented content follows it.
  An indented header is no header.
  The headers `Example`, `Examples`, `Notes` and `References` are headings.
- Some sections hold fields: `Args`, `Arguments`, `Attributes`, `Keyword Args`, `Methods`, `Other Parameters`, `Parameters`, `Raises`, `Receives` and `Warns`.
  In an entry such as `url (str): The URL.`, the name and the type before the first colon are not prose.
  The description is prose, with its continuation lines and its paragraphs, and docutils reads it as the body of a field.
- In `Returns` and `Yields`, the text before the first colon of the first line is the type and is not prose.
- The content of the other sections is prose, and a doctest in it is code.

In the `numpy` style, as napoleon reads it:

- A section header and its underline are not prose, except the headers `Examples`, `Notes` and `References`, which are headings.
  An indented header is no header, and two blank rows end a section.
- In a section of fields or of returns, a line at the indent of the section holds a name and a type, as in `url : str`.
  That line is not prose.
  The indented description under it is prose.
- In `See Also`, the names of functions are not prose, and the text after a colon is.
- The content of the other sections is prose.

The `sphinx` style reads the docstring as `reStructuredText`, without napoleon.

## Settings

Write the settings in `.tersely.toml` at the root of the repository, with the keys at the top level.
Outside a git repository, Tersely reads them from the nearest folder at or above the current folder that holds `.tersely.toml` or `pyproject.toml`.

```toml
exclude = ["vendor/*", "*.generated.py"]
min-severity = "warning"
line-length = 100
docstring-style = "sphinx"
required-version = ">=0.0.4"
line-tags = ["Guide:"]
paragraph-tags = ["@contract", "Returns:"]
block-ignores = ['(?s)Permission is hereby granted.*?DEALINGS IN\s+THE\s+SOFTWARE\.']
token-ignores = ['Copyright (\(c\) )?\d{4}.*']
trailers = ["Jira", "Reviewed-on"]

[severity]
SentenceLength = "warning"
Overused = "warning"

[per-file-severity]
"tests/*" = { SentenceLength = "suggestion" }

[terms]
row = ["record", "entry"]
"time slot" = ["period"]
```

If `.tersely.toml` does not exist, Tersely reads the same keys from `[tool.tersely]` in `pyproject.toml` at the root:

```toml
[tool.tersely]
exclude = ["vendor/*", "*.generated.py"]

[tool.tersely.per-file-severity]
"tests/*" = { SentenceLength = "suggestion" }
```

If `.tersely.toml` exists, Tersely does not read `pyproject.toml`.

A folder below the root can hold its own configuration, as in ruff:

- Each file takes the configuration of the nearest folder at or above it, up to the root of the repository.
  A configuration is `.tersely.toml`, or a `pyproject.toml` with a table `[tool.tersely]`.
- A configuration stands alone: a key that it does not hold has its default.
- `extend = "../.tersely.toml"` takes the settings of another file, a path from the folder of the configuration.
  Each key of the configuration replaces the same key of that file.
- A glob of `exclude` and `per-file-severity` matches the path from the folder of its configuration.
- `--config PATH` and `--isolated` apply one configuration to every file.
- `min-severity` of the configuration at the root sets the output, and `rules` and `check-msg` read the configuration at the root.

- `exclude` is a list of globs.
  A glob matches the path from the folder of the configuration, and `*` also matches `/`.
  `tersely check` skips the matching files for every rule.
  These globs add to each `--exclude` glob.
- `severity` is a table from a rule ID to a severity: `suggestion`, `warning` or `error`.
  The IDs are the structural rules and the rules of prose (see [Rules](rules.md)).
  It replaces the default severity of the rule (see [Severity and exit status](cli.md#severity-and-exit-status)).
  A project takes every rule, and no setting disables a rule or picks some rules.
  `suggestion` is the lowest level, and a finding of that level stays: `min-severity` decides whether the output shows it.
  `Suppression` cannot be in the table.
- `per-file-severity` is a table from a glob to a table from a rule ID to a severity, such as `"*.md" = { LineBreak = "suggestion" }`.
  For the files that the glob matches, it replaces the `severity` of the project and the default severity of the rule.
  The globs work as the globs of `exclude` do.
  If two globs match one file and set one rule, the glob that sorts later as text wins, whatever the order of writing.
  A glob that starts with `*` sorts before a glob that starts with a letter, a digit or a dot, so `"docs/*.md"` wins over `"*.md"`.
- A configuration that holds `select`, `ignore` or `per-file-ignores` is an error, and its message names the replacement.
- `min-severity` is the lowest severity that the output shows, `warning` by default.
- `line-length` is the number of columns of a full line of a comment, 120 by default.
  `LineLength` and `LineBreak` use it.
- `markdown-line-length` is the number of columns of a full line of Markdown, for a project that breaks its Markdown at a width.
  By default, it is not set, and each sentence of Markdown takes one line, so that a diff shows each changed sentence.
  A project that breaks the lines of its Markdown by hand lowers `LineBreak` for it to `suggestion` in `per-file-severity`.
- `fragment-words` is the number of words up to which `Fragment` reports a phrase, 3 by default.
- `diff-algorithm` is the algorithm of the diffs of Tersely, with the names of git: `"myers"` (the default), `"minimal"`, `"patience"` or `"histogram"`.
  `myers` bounds the cost of its search as git does, so a diff of many changed lines stays fast.
  `minimal` searches for the smallest set of changes without a bound, and takes long when many lines change.
  `patience` and `histogram` anchor the diff on the lines that occur rarely.
  `check --fix-dry-run`, `check --comments-only`, `check --same-structure` and `deletions` use it, and `--diff-algorithm` takes the same names and wins over the key.
- `docstring-style` is the style of the docstrings of Python code: `"google"` (the default), `"numpy"` or `"sphinx"`.
  Tersely reads each docstring by that style (see [Doc comment formats](#doc-comment-formats)).
- `scaladoc-style` is the style of the Scaladoc comments of Scala code: `"markdown"` (the default) or `"wiki"`.
  Tersely reads each `/**` comment by that style.
- `js-doc-style` is the style of the JSDoc comments of JavaScript code: `"jsdoc"` (the default) or `"jsdoc-markdown"`.
  Tersely reads each `/**` comment by that style, and TypeScript follows TypeDoc whatever the key says.
- `ruby-doc-style` is the style of the doc comments of Ruby code: `"yard"` (the default), `"yard-rdoc"` or `"yard-markdown"`.
  Tersely reads each block that YARD documents by that style.
- `lua-doc-style` is the style of the doc comments of Lua code: `"luacats"` (the default), `"ldoc"`, `"ldoc-markdown"` or `"ldoc-commonmark"`.
  Tersely reads each doc comment by that style.
  A block that the style does not take is a comment.
- `js-doc-style` is the style of the JSDoc comments of JavaScript code: `"jsdoc"` (the default) or `"jsdoc-markdown"`.
  The default reads a description as HTML, as JSDoc does without a plugin, and `"jsdoc-markdown"` reads it as Markdown, as the plugin `markdown` does.
- `extensions` is a table from an extension to an extension that Tersely reads, such as `inc = "cpp"` or `mdx = "md"`.
  Tersely reads a file of the first extension as a file of the second.
  The globs of `exclude` and `per-file-severity` still match the real path.
- `required-version` is a version specifier, such as `">=0.0.4"` or `">=0.0.4,<0.1"`, that the version of Tersely must meet.
  It takes the comparisons `==`, `!=`, `>=`, `<=`, `>` and `<`.
  If the version does not meet it, every command that reads the configuration stops with exit status 2.
- `line-tags` and `paragraph-tags` name the tags of the project, which every comment reads, beside the commands of the doc comment formats (see [Doc comment formats](#doc-comment-formats)).
  A tag is a name, with or without `@` or `\`, such as `@contract`, or a label that ends with a colon, such as `Returns:`.
  A label starts the comment text without `@` or `\`, and it matches only in its own case.
  In a Markdown file, a label starts a line in the same way, and a tag with `@` or `\` is text.
  The text of a line tag, such as `Guide: guide/model.md`, names code or structure, so it is not prose, and no rule reads it.
  A tag whose text is prose is a paragraph tag.
  The text after a paragraph tag, such as `cause: The set has no such column.`, is prose that can continue on the next lines.
  So `Sentence` asks for a stop at its end, and `Fragment` does not count the label as a phrase before a colon.
  A comment that is no doc comment of a supported format, such as `// @param x ...`, reads only these tags.
  The default labels, such as `TODO:`, apply to every comment.
  The tags of the project work in a doc comment of these formats too.
- `extend` is the path of another configuration file, from the folder of the configuration.
  The configuration takes the settings of that file, and each of its own keys replaces the same key of that file.
- `block-ignores` is a list of regular expressions.
  In a code file, Tersely matches each expression against the text of each comment block.
  A comment block is the comment lines that follow each other, joined with newlines, in source order.
  A comment after code on its line is a block of its own.
  In a Markdown file, Tersely matches each expression against the whole file.
  The expressions use the syntax of the Rust crate `regex` with no flags.
  The crate `fancy-regex` reads an expression with a lookaround or a backreference.
  Write `(?s)` at the start of an expression to let `.` match a newline.
- `token-ignores` is a list of regular expressions.
  Tersely matches each expression within each comment line, and within each line of a Markdown file.
- Tersely replaces each match of `block-ignores` and `token-ignores` with spaces of the same length, and it keeps the newlines.
  A match of `token-ignores` that text follows on its line becomes a code span of the same length, such as `` `_____` ``, instead.
  So the words after it keep their place in the sentence, and a match at the head of a line does not indent the line.
  This happens before any check runs.
  So neither the structural checks nor the rules of prose see the text, and the positions of the other findings stay the same.
  A fix writes the text of the file, so the text of each match stays as it is.
  See [Skip a license notice](#skip-a-license-notice).
- `terms` is a table from a term of the project to a list of other names of the same thing.
  The rule `Terms` reports each other name, in comments, in Markdown files and in commit messages, and it names the term.
  It matches whole words and ignores case, so list each form, such as a plural, that the project does not want.
  A name can be in one place only: as a term, or as another name of one term.
- `trailers` is a list of trailer keys that `check-msg` does not check.
  The comparison ignores case.
- A missing file, table or key adds nothing.
  An unknown key, a value of the wrong type, an invalid regular expression or an unknown rule ID is an error.
  The command prints the error and exits 2.

## Skip a license notice

In comments, Tersely skips the lines that hold `SPDX-License-Identifier:`, `SPDX-FileCopyrightText:`, `REUSE-IgnoreStart` or `REUSE-IgnoreEnd`.
It checks the other lines of a license notice, such as the text of the MIT license.
Name the notice in `block-ignores`, and a copyright line in `token-ignores`:

```toml
block-ignores = [
  # The MIT license, from its title to its last line.
  '(?s)MIT License.*?DEALINGS IN\s+THE\s+SOFTWARE\.',
  # The Apache License 2.0, from its first line to its last line.
  '(?s)Licensed under the Apache License.*?limitations under the License\.',
]
token-ignores = [
  # A copyright line, such as `Copyright (c) 2026 Name` or `Copyright 2026 Name`.
  'Copyright (\(c\) )?\d{4}.*',
]
```

Single quotes make a TOML literal string, so the backslashes need no escape.
The expressions match the text of the comment without its delimiters, such as `#` or `//`.
They match whatever line breaks the notice has.

## Skip the argument of a tag

A tag of the project can take an argument, such as the name in `/// @contract max_digits: The value is from 0 to 9.`.
Tersely does not know which tags take one, so it reads the argument as prose.
`Fragment` takes a name before a colon for a label, and reports it.
Name the argument and its colon in `token-ignores`:

```toml
paragraph-tags = ["@contract"]
token-ignores = [
  # The name after `@contract`, with its colon.
  '(?<=@contract )\w+:?',
]
```
