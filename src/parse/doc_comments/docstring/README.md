# Docstrings in Python

This reader extracts a Python docstring and passes its text to the [reStructuredText grammar](../../rst/prose.md), a port of the body parser of docutils.
For a docstring in the `google` or `numpy` style it also ports the recognition of sections and fields of napoleon (part of Sphinx, BSD-2-Clause).
In the styles of mkdocstrings it ports the sections of Griffe 2.4.1 (ISC).
It reads their text as standard Markdown with `comrak` 1.4.0 ([The styles of mkdocstrings](#the-styles-of-mkdocstrings)).
A project names the style with `python` under `[doc-formats]` ([Settings of a project](#settings-of-a-project)).
This document describes what the reader adds to the grammar, and the [shared rules](../README.md) apply as well.

## What the reader derives from the source

`CPython` is under the PSF license, Sphinx and napoleon under BSD-2-Clause, and Griffe under ISC.
The reader derives each of its rules from these sources:

- Which strings are docstrings: [ast.get_docstring].
  For a variable, `VariableCommentPicker`, `comment_re` and `_collect_doc_comment` in `sphinx/pycode/parser.py` of Sphinx 9.2.0.
- The docstring of a property: `PropertyDocumenter` in `sphinx/ext/autodoc` of Sphinx 9.2.0.
- The value of a string: the table of escapes in "String and Bytes literals" of the language reference.
  Where it is silent, `decode_unicode_with_escapes` in `Parser/string_parser.c` and `_PyUnicode_DecodeUnicodeEscapeInternal2` in `Objects/unicodeobject.c` of `CPython` 3.15.2 decide, with the names of `unicodedata` (Unicode 17.0.0).
- The lines and the margin: `prepare_docstring` in `sphinx/util/docstrings.py`, `dedent_docstring`, `filter` and `ModuleAnalyzer.analyze` of Sphinx 9.2.0.

## Which comments are doc comments

- A docstring is the first statement of a module, a class or a function, when it is a string literal ([PEP 257], [ast.get_docstring]).
  A literal with a `b`, `f` or `t` prefix is not a docstring.
- A string after a docstring is an additional docstring, and a string after an assignment is an attribute docstring ([PEP 257]).
- A `#:` comment before a variable, or after it on its line, documents the variable ([autodoc]).
  In the styles of mkdocstrings it is a plain comment.
- The docstring of a property is the docstring of a variable.
  A function in a class is a property when one of its decorators is `property`, `cached_property`, `abstractproperty` or `getter`.
  The name can also be the last part of a dotted name, such as `functools.cached_property`.
- Adjacent string literals without a prefix form one docstring ([the language reference]).
  The prefixes and the quotation marks of each part, the blanks, the line ends and the comments between the parts are `Dropped`.
- A file whose syntax the grammar of tree-sitter does not accept produces no docstring and no comment.
  The grammar rejects some valid syntax too, such as `def f[T = int](x: T)` of Python 3.13.
  `tersely check` prints a note for such a file.

## The text of a comment

- The text of a docstring is the value of its string literal, and a part with an `r` or `R` prefix retains its backslashes.
  A decoded character occupies the place of its escape, so a prose character there is not the source character.
  An escape that Python rejects, and a name that it does not know, stay as written.
  A surrogate is not a character of Rust, so the reader replaces it with U+FFFD.
- The margin of a docstring and the blanks that it removes are `Dropped` ([Quirks](#quirks)).

## Backquotes

Text in one pair of backquotes with no role is text of the default role, `title-reference`, whose content is plain text ([Roles]).
The reader reads no `conf.py`, where a project can set `default_role`.
The project declares that role in its configuration instead, with `default-role` of `[rst]`.

<!-- tersely-off[table]: each row contains one value in each column for reference. -->
| Style | Result | Source |
|---|---|---|
| `sphinx` | `Prose` | [Roles] |
| `google` | `Prose` | [napoleon] |
| `numpy` | `Masked` | [Parameters], [Common reST concepts] |

<!-- tersely-on -->

In an `.rst` file, the reader classifies that text as `Prose`.
A declared `default-role` replaces the result of these three styles and of an `.rst` file.
The text then has the kind of the text of that role.
`code` produces `Masked`, and `emphasis` produces `Prose`.
A role that creates a reference, such as `autolink` or `py:obj`, produces `Prose` for a title before `<target>` and `Masked` for the rest.

## Bare URLs

A bare URL that docutils 0.23.1 links is `Masked`, by the [shared rules](../README.md#masked).
`Inliner.implicit_inline` (`docutils/parsers/rst/states.py`) decides which URLs it links.
A `PEP` or `RFC` reference is text, because Sphinx 9.2.0 sets `pep_references` and `rfc_references` to `None`.

## Sections of napoleon

The sections are those of `GoogleDocstring._sections` and `NumpyDocstring` (`sphinx/ext/napoleon/docstring.py`, Sphinx 9.2.0, [napoleon][napoleon: docstring-sections]).
Text outside a section follows the `sphinx` rules.
A description is a docstring of its own (`_consume_field`, `_consume_returns_section`, `_consume_inline_attribute`), so it can contain sections, lists, doctests and literal blocks.
The body of an admonition (`_parse_admonition`) and the body of a rubric (`_parse_generic_section`) are not such docstrings.
The sections of each kind are these:

- Fields: Args, Arguments, Parameters, Other Parameters, Receive, Receives, Keyword Args, Keyword Arguments, Attributes, Methods, Warns and Warn.
- Returns: Return, Returns, Yield and Yields.
- Raises: Raise and Raises.
- Admonitions: Attention, Caution, Danger, Error, Hint, Important, Note, Tip, Todo, Warning, Warnings and See Also.
- Rubrics: Example, Examples, Notes and References.

A comment such as `.. tersely-on` at the indent of the fields is a directive of Tersely, which napoleon does not recognize.
The reader removes that comment from the section before the rules of napoleon apply, and passes it to the parser of docutils.

The docstring of a variable follows `_parse_attribute_docstring` and `_consume_inline_attribute`.
It is an attribute docstring, a `#:` comment or the docstring of a property.
The reader follows napoleon and not numpydoc.
A project cannot add sections, and it excludes such a line with `ignore-tags` under `[doc-comments.docstring]`.

## The styles of mkdocstrings

The three `mkdocstrings-` styles parse a docstring into the sections of Griffe 2.4.1, and they parse each text of a section as standard Markdown.
Griffe splits the docstring first, and Markdown applies only inside a text that Griffe returns.
So a line that Griffe recognizes as a header, a field or a fence remains one, regardless of how Markdown parses it.

<!-- tersely-off[table]: each row contains one value in each column for reference. -->
| Part | Source |
|---|---|
| Which strings are docstrings | The visitor of Griffe (`griffe/_internal/agents/visitor.py`): the strings that it attaches to an object |
| The text of a docstring | `Docstring.__init__` (`griffe/_internal/models.py`) |
| The sections, the items and the text of each | `parse_google`, `parse_numpy` and `parse_sphinx` (`griffe/_internal/docstrings/`), with the functions that they call and their default options |
| The Markdown of a text | `comrak` 1.4.0, as the [shared rules](../README.md#markdown) say, and it decodes each character reference in raw HTML |
| Cross-references | [Cross-references] of mkdocstrings |

<!-- tersely-on -->

A directive of Tersely, such as `<!-- tersely-on -->`, can be at the indent of the items of a section.
In the Sphinx style, it can be between two fields.
Griffe does not recognize it, and reads it as an item or as a line of the field above it.
The reader separates it from the items and from a type, and reads it as a text of its own.

A tag that the project configures, such as `Safety:`, is the header of an admonition of Griffe when an indented block follows it.

## What each part becomes

<!-- tersely-off[table]: each row pairs a part of the format with its kind and source. -->
| Part | Becomes | Scope | Source |
|---|---|---|---|
| Opening prefix letters and opening quotes (one or three), closing quotes | `Dropped` | | [PEP 257] |

<!-- tersely-on -->

### Sections of napoleon in the styles `google` and `numpy`

<!-- tersely-off[table]: each row pairs a part of the format with its kind and source. -->
| Part | Becomes | Scope | Source |
|---|---|---|---|
| The header of a section, also of a rubric, and the underline of the NumPy style | `Dropped` | | [napoleon][napoleon: docstring-sections] |
| The name and the type of a field of a section of fields | `Dropped` | | [napoleon][napoleon: docstring-sections] |
| The type of a section of returns, and the exception of a section of raises | `Dropped` | | [napoleon][napoleon: docstring-sections] |
| The description of a field, of a return and of a raise | `Prose` | `Paragraph` | [napoleon][napoleon: docstring-sections] |
| The body of an admonition and of a rubric | `Prose` | `Paragraph` | [napoleon][napoleon: docstring-sections] |
| The text before the first colon of the first line of the docstring of a variable, its type | `Dropped` | | `_parse_attribute_docstring` and `_consume_inline_attribute` of Sphinx 9.2.0 |
| The names of a `See Also` item of the NumPy style | `Dropped` | | `_parse_numpydoc_see_also_section` of Sphinx 9.2.0 |
| The description of a `See Also` item of the NumPy style | `Prose` | `Paragraph` | `_parse_numpydoc_see_also_section` of Sphinx 9.2.0 |
| The lines of a `See Also` section where that function raises `ValueError` | `Prose` | `Paragraph` | `_parse_numpydoc_see_also_section` of Sphinx 9.2.0 |
| A `.. index::` line of the NumPy style | `Dropped` | | |

<!-- tersely-on -->

### The parts in the styles of mkdocstrings

<!-- tersely-off[table]: each row pairs a part of the format with its kind and source. -->
| Part | Becomes | Scope | Source |
|---|---|---|---|
| The header of a section with its colon, the type and the colon of an admonition that has a title after the colon, the line of dashes of the NumPy style, and a Sphinx field marker with its arguments | `Dropped` | | `parse_google`, `parse_numpy` and `parse_sphinx` of Griffe 2.4.1 |
| A title that Griffe returns: the text after the colon of a header, the type of an admonition that has none, and the header of an admonition of the NumPy style | `Prose` | `Heading(1)` | `parse_google`, `parse_numpy` and `parse_sphinx` of Griffe 2.4.1, [Markdown](../README.md#markdown) |
| What Griffe separates from a description: the name and the type of an item, the exception, the warning, the version of `Deprecated`, and the value of `:type:`, `:rtype:` and `:vartype:` | `Dropped` | | `parse_google`, `parse_numpy` and `parse_sphinx` of Griffe 2.4.1 |
| The margin and the blanks that Griffe removes from a text | `Dropped` | | `parse_google`, `parse_numpy` and `parse_sphinx` of Griffe 2.4.1 |
| Each other text that Griffe returns: the text outside sections, a description, the body of an admonition, a text of `Examples`, and the body of `Deprecated` | `Prose` | `Paragraph`, `Heading(level)`, `ListItem` or `BlockQuote` | `parse_google`, `parse_numpy` and `parse_sphinx` of Griffe 2.4.1, [Markdown](../README.md#markdown) |
| A doctest of `Examples`, as `_read_examples_section` recognizes it | No block | | `_read_examples_section` of Griffe 2.4.1 |
| An item or a field that the parser skips | `Prose` | `Paragraph`, `Heading(level)`, `ListItem` or `BlockQuote` | [Places of prose](../README.md#places-of-prose), [Markdown](../README.md#markdown) |
| The link text of a reference link that `comrak` finds with no definition | `Prose` | Inherited | [Cross-references] |
| The label of that reference link | `Dropped` | | [Cross-references] |

<!-- tersely-on -->

The lines of a doctest are recorded in `skips` as code.
The lines of a skipped item or field are a separate Markdown text.
The author is expected to fix the item.
In a text, the reader reads Markdown as it reads a Markdown file, without front matter.
Any other part of it becomes what the [shared rules](../README.md#markdown) say.
If one of the texts of a docstring nests more than 100 levels, the docstring produces no block, as the [shared rules](../README.md#nesting) specify.

## Patches

- The styles `sphinx`, `google` and `numpy` read the text with the [reStructuredText grammar](../../rst/prose.md) of an `.rst` file, and not with the shared Markdown.
  The reader adds to that grammar the default role of its style ([Backquotes](#backquotes)).
  In `google` and `numpy` it adds the sections of napoleon (`napoleon.rs`, [Sections of napoleon](#sections-of-napoleon)).
- The styles of mkdocstrings read each text with `blocks_cross_referencing` in `gfm.rs`, where a reference link with no definition is a link.
  The last rows of [The parts in the styles of mkdocstrings](#the-parts-in-the-styles-of-mkdocstrings) state what its text and its label become.

## Quirks

- The text of a docstring is the value of its string literal.
  So the reader decodes an escape of Python, and a prose character can differ from the source character at its place.
- The reader reads each text of the styles of mkdocstrings as standard Markdown, where mkdocstrings uses Python-Markdown ([Markdown]).
  So a text that only Python-Markdown parses as its author intended receives the findings of standard Markdown, and its author is expected to rewrite it.
  An admonition or a tab of the extensions of Python-Markdown, such as `!!! note`, is a paragraph there, and `markdown-dialect` reports its first line.
- A `#:` comment that touches no variable is not a doc comment.
  The reader of plain comments processes it, and its `:` remains in the text.
- The term of a definition list is `Dropped` also when it is a sentence, as in the [reStructuredText grammar](../../rst/prose.md).
- A `#:` line is one line, also when it contains another line boundary as a character, such as a form feed or `\x85`.
- The margin follows the documentation of [`inspect.cleandoc`], where the code of `CPython` differs.
  This rule also applies to the styles of mkdocstrings.

## Settings of a project

- `python` under `[doc-formats]` names the style of the docstrings.
  It applies to Python docstrings only.
  It has no default.
  - `"sphinx"` reads the docstring as reStructuredText with its fields, and without sections.
  - `"google"` and `"numpy"` add the sections of napoleon to that reading.
  - `"mkdocstrings-google"`, `"mkdocstrings-numpy"` and `"mkdocstrings-sphinx"` read Markdown, with the sections of Griffe.
  - Without a style, or with `"none"`, a docstring is a string and not a comment, as Python reads it.
- A `#:` comment is a doc comment in the first three styles only, and otherwise a plain comment.
- `[doc-comments.docstring]` accepts `prose-tags` and `ignore-tags`.
  [Tags of a project](../../../../docs/formats/index.md#tags-of-a-project) states what a name and a label match.
- `default-role` of `[rst]` declares the `default_role` of a Sphinx project ([Backquotes](#backquotes)).
- In the first three styles, write code between two pairs of backquotes, after `::`, in a directive such as `code-block`, or in a doctest.
  In the `mkdocstrings-` styles, write it in a code span or in a fence.
- In `"google"`, a section such as `Args:` needs indented content under it.
  The name and the type before the first colon of an entry, such as `url (str):`, are not prose.
- An `.rst` file never contains a section of napoleon, because napoleon runs on docstrings only ([napoleon]).
- Every setting of Sphinx, napoleon, Griffe and mkdocstrings retains its default value, because a reader does not read the build settings ([shared rules](../README.md#places-of-prose)).

[PEP 257]: https://peps.python.org/pep-0257/#what-is-a-docstring
[ast.get_docstring]: https://docs.python.org/3/library/ast.html#ast.get_docstring
[autodoc]: https://www.sphinx-doc.org/en/master/usage/extensions/autodoc.html#doc-comments-and-docstrings
[the language reference]: https://docs.python.org/3/reference/lexical_analysis.html#string-literal-concatenation
[`inspect.cleandoc`]: https://docs.python.org/3/library/inspect.html#inspect.cleandoc
[napoleon]: https://www.sphinx-doc.org/en/master/usage/extensions/napoleon.html
[Roles]: https://docutils.sourceforge.io/docs/ref/rst/roles.html#title-reference
[Parameters]: https://numpydoc.readthedocs.io/en/latest/format.html#parameters
[Common reST concepts]: https://numpydoc.readthedocs.io/en/latest/format.html#common-rest-concepts
[napoleon: docstring-sections]: https://www.sphinx-doc.org/en/master/usage/extensions/napoleon.html#docstring-sections
[Cross-references]: https://mkdocstrings.github.io/usage/#cross-references
[Markdown]: https://zensical.org/docs/authoring/markdown/
