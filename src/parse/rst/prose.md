# reStructuredText

This grammar reads reStructuredText: a whole `.rst` file, and the text of a Python docstring.
It ports the parsing of docutils, which is public domain with files under BSD-2-Clause.
That means the states, the state machine and the inliner, with no transform, writer or directive implementation.
This document maps each node of docutils to the kinds of its bytes, and the [shared rules](../doc_comments/README.md) contain the defaults.
Text that the grammar defines is `Prose`, code is `Masked`, and the rest of its syntax is `Dropped`.
Code blocks, doctests and tables produce no block, so the text after them starts a new block.
The [reader of docstrings](../doc_comments/docstring/README.md) strips the quotation marks and the margin of a docstring first.

## The lines of a text

- A line ends at a line feed.
  A carriage return before it, a vertical tab, a form feed and the Unicode separators are whitespace and split no line.
- The grammar removes the whitespace at the end of each line.
- A byte order mark at the start of a file is no text of the first line, as docutils decodes the file.
- A tab counts up to the next multiple of 8 columns, as in docutils.
  The grammar measures an indent in columns and retains the bytes of the text.
- An `.rst` file has no quotation marks, no margin and no first-line rule.
- The grammar reads no `conf.py` ([Places of prose](../doc_comments/README.md#places-of-prose)).
- It does not follow a `default-role` directive in the text either.

## What each part becomes

The nodes are those of the docutils parser.
A block inside a list item or a block quote has the scope of the outermost item or block quote.
This applies to the blocks that stay prose.
A code block or a table inside an item produces no block.

<!-- tersely-off[table]: each row pairs a part of the format with its kind and source. -->
| Node | Becomes | Scope | Source |
|---|---|---|---|
| Paragraph | Prose | Paragraph | [Markup](https://docutils.sourceforge.io/docs/ref/rst/restructuredtext.html#paragraph) |
| Bullet list and enumerated list: each item | Prose | `ListItem` | [Markup](https://docutils.sourceforge.io/docs/ref/rst/restructuredtext.html#bullet-list) |
| List marker (bullet or enumerator) | Dropped | | [Markup](https://docutils.sourceforge.io/docs/ref/rst/restructuredtext.html#enumerated-lists) |
| Definition list: the definition | Prose | Paragraph | [Markup](https://docutils.sourceforge.io/docs/ref/rst/restructuredtext.html#definition-lists) |
| Definition list: the term and the classifiers | Dropped | | [Markup](https://docutils.sourceforge.io/docs/ref/rst/restructuredtext.html#definition-lists) |
| Field list: the body of a field | Prose | Paragraph | [Markup](https://docutils.sourceforge.io/docs/ref/rst/restructuredtext.html#field-lists) |
| Field list: the marker and the name | Dropped | | [Markup](https://docutils.sourceforge.io/docs/ref/rst/restructuredtext.html#field-lists) |
| Option list: the description | Prose | Paragraph | [Markup](https://docutils.sourceforge.io/docs/ref/rst/restructuredtext.html#option-list) |
| Option list: the option group | Dropped | | [Markup](https://docutils.sourceforge.io/docs/ref/rst/restructuredtext.html#option-list) |
| Line block: the text of each line | Prose | Paragraph, with a hard Break between two lines | [Markup](https://docutils.sourceforge.io/docs/ref/rst/restructuredtext.html#line-blocks) |
| Line block: the bar | Dropped | | [Markup](https://docutils.sourceforge.io/docs/ref/rst/restructuredtext.html#line-blocks) |
| Block quote | Prose | `BlockQuote` | [Markup](https://docutils.sourceforge.io/docs/ref/rst/restructuredtext.html#block-quotes) |
| Attribution of a block quote | Prose | `BlockQuote` | [Markup](https://docutils.sourceforge.io/docs/ref/rst/restructuredtext.html#block-quotes) |
| Attribution marker (`--`, `---`, em dash) | Dropped | | [Markup](https://docutils.sourceforge.io/docs/ref/rst/restructuredtext.html#block-quotes) |
| Literal block, quoted literal block, doctest block | No block | | [Markup](https://docutils.sourceforge.io/docs/ref/rst/restructuredtext.html#literal-blocks) |
| The `::` that ends a paragraph, see below | Dropped | | [Markup](https://docutils.sourceforge.io/docs/ref/rst/restructuredtext.html#literal-blocks) |
| Table (grid or simple) | No block | | [Markup](https://docutils.sourceforge.io/docs/ref/rst/restructuredtext.html#tables), and [Tables](../doc_comments/README.md#tables) |
| Section title | Prose | Heading(level) | [Markup](https://docutils.sourceforge.io/docs/ref/rst/restructuredtext.html#sections) |
| Underline, overline, transition | Dropped | | [Markup](https://docutils.sourceforge.io/docs/ref/rst/restructuredtext.html#transitions) |
| Footnote and citation: the body | Prose | Paragraph | [Markup](https://docutils.sourceforge.io/docs/ref/rst/restructuredtext.html#footnote) |
| Footnote and citation: the label | Dropped | | [Markup](https://docutils.sourceforge.io/docs/ref/rst/restructuredtext.html#citations) |
| Hyperlink target, anonymous target | Dropped | | [Markup](https://docutils.sourceforge.io/docs/ref/rst/restructuredtext.html#hyperlink-target) |
| Substitution definition: the text of `replace` | Prose | Paragraph | [Markup](https://docutils.sourceforge.io/docs/ref/rst/restructuredtext.html#substitution-definitions) |
| Substitution definition: the name and every other embedded directive | Dropped | | [Markup](https://docutils.sourceforge.io/docs/ref/rst/restructuredtext.html#substitution-definitions) |
| Comment, including an empty comment | Dropped, and its text goes to `markup` | | [Markup](https://docutils.sourceforge.io/docs/ref/rst/restructuredtext.html#comments), and Tersely finds its own directives in that text |
| Directive: the marker | Dropped | | [Markup](https://docutils.sourceforge.io/docs/ref/rst/restructuredtext.html#directives) |
| Directive: arguments, options and content | see the directive table | | [Directives](https://docutils.sourceforge.io/docs/ref/rst/directives.html) |
| Directive that no table names: the marker and the name | Dropped | | [Directives](https://docutils.sourceforge.io/docs/ref/rst/directives.html) |
| Directive that no table names: the rest of its block | Prose | Paragraph | The docs do not describe it ([Places of prose](../doc_comments/README.md#places-of-prose)) |
| The first field list of an `.rst` file | Dropped, except the bodies of `Abstract` and `Dedication` | | [Sphinx](https://www.sphinx-doc.org/en/master/usage/restructuredtext/field-lists.html#file-wide-metadata), [bibliographic fields](https://docutils.sourceforge.io/docs/ref/rst/restructuredtext.html#bibliographic-fields) |
| End of a line inside a block | Soft Break | | [Markup](https://docutils.sourceforge.io/docs/ref/rst/restructuredtext.html#paragraph) |

<!-- tersely-on -->

A comment that opens with `end of inclusion from "` is the log of an `include` directive.
It produces nothing, and `markup` does not receive its text.

The `::` that ends a paragraph:

- After whitespace, the whitespace and both colons are `Dropped`.
- After text, the first colon is `Prose` and the second is `Dropped`.
- A paragraph that contains only `::` is a `Dropped` line.
- At the end of the input, a paragraph that ends with `::` has no block after it and still drops one colon.

The level of a section title is the depth of the section that the parser opens: the first adornment style is level 1.
The reader caps the level at 6.
The parser opens a section only in the document itself.
A title in a nested body, such as a list item, a block quote or a directive, is `Dropped` with its underline and overline.
So is a title that the parser rejects: one whose overline differs from its underline, and one whose style skips a level.
Sphinx parses some contents with titles (`allow_section_headings=True`, `Only.run`), and a title there opens a section.
They are the content of an object description of a domain, of `py:module`, of `only` and of `ifconfig`.
A docstring can contain titles at its top level.

reStructuredText has no character references, so the text stays `Prose` as written ([Character references](../doc_comments/README.md#character-references)).

### Metadata of an `.rst` file

- When only invisible nodes precede the first field list of a file, that list is metadata ([Sphinx](https://www.sphinx-doc.org/en/master/usage/restructuredtext/field-lists.html#file-wide-metadata)).
  A comment, a hyperlink target and a substitution definition are invisible.
  So are these directives: `raw`, `meta`, `role`, `default-role`, `rst-class`, `cssclass`, `contents`, `sectnum`, `section-numbering`, `target-notes`, `title`, `index`, `default-domain`, `sectionauthor`, `codeauthor`, `moduleauthor` and `replace`.
  All its fields are `Dropped`.
- The bodies of `Abstract` and `Dedication` stay `Prose` ([bibliographic fields](https://docutils.sourceforge.io/docs/ref/rst/restructuredtext.html#bibliographic-fields)).
- This rule applies to every `.rst` file, whether Sphinx or docutils alone reads it.
- A section title, a paragraph or any other content before a field list ends the metadata.
  That field list follows the plain field rules, or the info field rules inside a Python directive.

## Inline nodes

Each inline node of the docutils inliner maps as follows.
The escaped character of `\x` is `Prose` and its backslash is `Dropped`.
A backslash before whitespace or a line end is `Dropped` with that whitespace.
A backslash inside an inline literal or a literal block means nothing.
A construct that the inliner does not recognize is text, so `*args` and `2 * x` are `Prose`.

<!-- tersely-off[table]: each row pairs a part of the format with its kind and source. -->
| Node | Prose | Masked | Dropped | Source |
|---|---|---|---|---|
| Emphasis, strong | the text | | the asterisks | [Markup](https://docutils.sourceforge.io/docs/ref/rst/restructuredtext.html#emphasis) |
| Inline literal | | the text | the backquotes | [Markup](https://docutils.sourceforge.io/docs/ref/rst/restructuredtext.html#inline-literals) |
| Interpreted text with a code role | | the text | the backquotes and the role marker | [Markup](https://docutils.sourceforge.io/docs/ref/rst/restructuredtext.html#interpreted-text), and [Masked](../doc_comments/README.md#masked) |
| Interpreted text with no role, `` `text` `` | the text | | the backquotes | [Interpreted text](https://docutils.sourceforge.io/docs/ref/rst/restructuredtext.html#interpreted-text), and [Roles](https://docutils.sourceforge.io/docs/ref/rst/roles.html#title-reference): the default role is `title-reference`; the `numpy` style of a docstring reads a name, and the project can declare another role, see the [page](../doc_comments/docstring/README.md#backquotes) of docstrings |
| Interpreted text with a role of the list below, and the text before `<target>` | the text | | the rest | [Roles](https://docutils.sourceforge.io/docs/ref/rst/roles.html#standard-roles) |
| Hyperlink reference `name_`, `name__` | `name` | | the underscores | [Markup](https://docutils.sourceforge.io/docs/ref/rst/restructuredtext.html#hyperlink-reference) |
| Hyperlink reference `` `phrase`_ `` or `` `phrase`__ `` | the phrase | | the backquotes and underscores | [Markup](https://docutils.sourceforge.io/docs/ref/rst/restructuredtext.html#hyperlink-reference) |
| Hyperlink reference with an embedded target | the phrase | | `<target>`, the backquotes and the underscores | [Markup](https://docutils.sourceforge.io/docs/ref/rst/restructuredtext.html#embedded-uris-and-aliases) |
| Hyperlink reference with no text, `` `<target>`_ `` | | the target | the brackets, backquotes and underscores | [Markup](https://docutils.sourceforge.io/docs/ref/rst/restructuredtext.html#embedded-uris-and-aliases) |
| Inline internal target | the text | | the underscore and backquotes | [Markup](https://docutils.sourceforge.io/docs/ref/rst/restructuredtext.html#inline-internal-targets) |
| Footnote reference (`[1]_`, `[#]_`, `[#name]_`, `[*]_`) and citation reference | | | the whole reference, and the whitespace before a footnote reference | [Markup](https://docutils.sourceforge.io/docs/ref/rst/restructuredtext.html#footnote-reference) |
| Substitution reference, also with `_` or `__` after it | | the name | the bars and underscores | [Markup](https://docutils.sourceforge.io/docs/ref/rst/restructuredtext.html#substitution-references) |
| Standalone hyperlink (URL or email address) | | the text | | [Markup](https://docutils.sourceforge.io/docs/ref/rst/restructuredtext.html#standalone-hyperlink), and [Masked](../doc_comments/README.md#masked) |

<!-- tersely-on -->

docutils links no URL in the text of an emphasis, a strong, an interpreted text, a phrase reference or an inline internal target.
There a bare URL is `Masked` as the extended autolinks of GFM find it ([Masked](../doc_comments/README.md#masked)).

Roles whose text is `Prose` are `emphasis`, `strong`, `subscript`, `superscript`, `title-reference`, `abbreviation`, `acronym` and `dfn`.
The role `term` accepts `title <target>` as `ref` does, but a text with no title is `Prose`.
For `abbr`, the abbreviation is `Prose` and the explanation in parentheses is `Dropped`.
The roles `ref`, `doc`, `numref`, `download`, `any` and the roles of the domains have `Prose` text only when a title precedes `<target>`.
Every other role produces `Masked`.
The pages are [Roles](https://docutils.sourceforge.io/docs/ref/rst/roles.html#standard-roles) and [Sphinx roles](https://www.sphinx-doc.org/en/master/usage/referencing.html).

## Directives

The parser splits a directive into arguments, options and content.
The table says what each part is.
A directive error that docutils reports does not change the kinds, so an invalid directive retains the kinds of a valid one.
An option value can span several lines.
The inline nodes apply in a `subtitle` and in a `caption`, but not in an `alt` or in the `caption` of `toctree` and `autosummary`.

<!-- tersely-off[table]: each row contains one value in each column for reference. -->
| Directive | Argument | Options | Content |
|---|---|---|---|
| `attention`, `caution`, `danger`, `error`, `hint`, `important`, `note`, `tip`, `warning`, `seealso`, `todo` | none | Dropped | Prose, in the scope of the place |
| `admonition`, `topic`, `sidebar` | Prose, Heading(1) | Dropped, but `subtitle` of `sidebar` is Heading(2) | Prose |
| `contents` | Prose, Heading(1) | Dropped | none |
| `rubric` | Prose, Heading(1), or the level of `heading-level` | Dropped | none |
| `epigraph`, `highlights`, `pull-quote` | none | Dropped | Prose, `BlockQuote` |
| `compound`, `header`, `footer` | none | Dropped | Prose |
| `container`, `rst-class`, `cssclass` | Dropped | Dropped | Prose |
| `figure` | Dropped | `alt` is `AltText`, others Dropped | the caption is `AltText`, the legend is Prose |
| `image` | Dropped | `alt` is `AltText`, others Dropped | none |
| `line-block` | none | Dropped | Prose, as a line block |
| `table`, `list-table`, `csv-table` | `AltText`: the title | Dropped | No block |
| `code`, `math`, `raw`, `parsed-literal` | Dropped | Dropped | No block |
| `code-block`, `sourcecode`, `literalinclude` | Dropped | `caption` is `AltText`, others Dropped | No block |
| `testcode`, `doctest`, `testoutput`, `testsetup`, `testcleanup`, `productionlist` | Dropped | Dropped | No block |
| `graphviz`, `graph`, `digraph` | Dropped | `alt` and `caption` are `AltText`, others Dropped | No block |
| `inheritance-diagram` | Dropped | `caption` is `AltText`, others Dropped | none |
| `autosummary` | none | `caption` is `AltText`, others Dropped | Dropped |
| `toctree` | none | `caption` is `AltText`, others Dropped | Dropped |
| `versionadded`, `versionchanged`, `deprecated`, `versionremoved`, `version-added`, `version-changed`, `version-deprecated`, `version-removed` | the version is Dropped, a second argument is Prose | Dropped | Prose |
| `centered` | Prose, Paragraph | Dropped | none |
| `hlist`, `acks` | none | Dropped | Prose, a bullet list, scope `ListItem` |
| `glossary`, `std:glossary` | none | Dropped | Prose, a definition list |
| `only`, `ifconfig` | Dropped | Dropped | Prose |
| `module`, `py:module` | Dropped | Dropped | Prose |
| the object descriptions of a domain, such as `py:function`, `py:class` and `py:method` | the signature is Dropped | Dropped | Prose, with the info fields below |
| `automodule`, `autoclass`, `autoexception`, `autofunction`, `autodecorator`, `autodata`, `automethod`, `autoattribute`, `autoproperty` | Dropped | Dropped | Prose, with the info fields below |
| `index`, `todolist`, `meta`, `include`, `role`, `default-role`, `sectnum`, `section-numbering`, `target-notes`, `title`, `date`, `unicode`, `tabularcolumns`, `highlight`, `default-domain`, `sectionauthor`, `codeauthor`, `moduleauthor` | Dropped | Dropped | Dropped |

<!-- tersely-on -->

- `replace` is `Prose` inside a substitution definition and `Dropped` elsewhere.
- A caption and an `alt` option are `AltText`, the scope of a caption.
- The Python object directives are `py:function`, `py:data`, `py:class`, `py:exception`, `py:method`, `py:classmethod`, `py:staticmethod`, `py:attribute`, `py:property`, `py:type`, `py:decorator` and `py:decoratormethod`, with or without the prefix.
  The directives of other domains have the same shape.
  Only `c:function`, `c:macro`, `js:function`, `js:method` and `js:class` have an info-field rule, which is the one below with the type fields of their domain.

The pages are [directives of docutils](https://docutils.sourceforge.io/docs/ref/rst/directives.html), [directives of Sphinx](https://www.sphinx-doc.org/en/master/usage/restructuredtext/directives.html) and [autodoc](https://www.sphinx-doc.org/en/master/usage/extensions/autodoc.html).

### The info fields of the domains

The rules of the Python domain apply to a field list that is a direct child of a docstring.
They apply to one in the content of a Python object directive too ([Python domain](https://www.sphinx-doc.org/en/master/usage/domains/python.html#info-field-lists)).
A field list in a list item or in a block quote follows the plain field rules.
So does one in an `.rst` file outside a directive of a domain.
All its bodies are `Prose`.

- The marker with its argument is `Dropped`.
- In the Python domain, the bodies of `param`, `parameter`, `arg`, `argument`, `keyword`, `kwarg` and `kwparam` are `Prose`.
- So are those of `var`, `ivar`, `cvar`, `raises`, `raise`, `exception`, `except`, `returns` and `return`.
- In the Python domain, the bodies of `type`, `paramtype`, `vartype`, `rtype` and `meta` are `Dropped`, and every other field is `Prose`.
- In `c:function` and `c:macro`, the bodies of `type` and `rtype` are `Dropped` and every other field is `Prose`.
- In `js:function`, `js:method` and `js:class`, the bodies of `paramtype`, `type` and `rtype` are `Dropped` and every other field is `Prose`.
