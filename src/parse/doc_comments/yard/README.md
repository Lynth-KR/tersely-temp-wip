# YARD comments in Ruby

This reader reads the body and the descriptions that YARD names.
It follows YARD 0.9.47 for the tags, the directives, the references and the macros, and it parses the text with comrak 1.4.0.
A project names the format with `ruby = "yard"` under `[doc-formats]`, and the table of its tags is `[doc-comments.yard]`.

## What the reader derives from the source

The reader has a grammar of its own, and it derives each of its rules from these functions of YARD 0.9.47:

- [`RubyParser#on_comment`], [`#insert_comments`] and [`#add_comment`], for the comments that form a docstring.
- [`DocstringParser#parse_content`], [`DocstringParser#parse`] and [`DocstringParser#tag_is_directive?`], for the main description and the tags.
- [`DefaultFactory#parse_tag_with_types`] and [`DefaultFactory#extract_name_from_text`], for the content of a tag.
- [`HtmlHelper#resolve_links_in_text`], for the references in braces.
- `MacroObject::MACRO_MATCH` (`macro_object.rb:30`) and [`MacroObject.expand`], for the variables of a macro.

The reader parses the text as CommonMark with the extensions of GFM, as the [shared rules](../README.md#markdown) specify.
YARD 0.9.47 reads no alert, so the marker in `> [!NOTE]` is `Prose`.

## Which comments are doc comments

- A comment that YARD 0.9.47 attaches to a documented object is a doc comment.
  The guide leaves this to the source parser, so [`RubyParser#on_comment`], [`#insert_comments`] and [`#add_comment`] determine which comments form one and which statement it documents.
  A run that ends with `#-` documents nothing ([Disconnecting blocks]).
- The documented objects are classes, modules, instance and singleton methods, constants, class variables, aliases and attributes.
  A call of a DSL is one too, as [custom DSL methods] describes it.
  Its comment opens with `##`, or contains a directive or one of the tags `@method`, `@attribute`, `@overload`, `@visibility`, `@scope` and `@return`.
- A detached comment in which YARD parses a directive is a doc comment ([directives]).
- The magic comments at the start of a file are metadata of `RubyParser#on_comment`.
- The reader of plain comments reads the other comments.

## The text of a comment

- The prefix of each line and the delimiters of an embedded comment are `Dropped`.
- The main description and the tags are what [`DocstringParser#parse_content`] and [`DocstringParser#parse`] return, also in a nested docstring.
  [`DocstringParser#tag_is_directive?`] determines which tags are directives.
- A tag continues on the lines indented by more than one space ([tag guide]).
- A built-in tag whose head [`DefaultFactory#parse_tag_with_types`] rejects retains its text as prose.
  Tersely reports the rule `malformed-doc-comment` at the `@` of the tag.

## What each part becomes

Marks that open or shape a recognized block are `Dropped`.
Other text inside a place of prose remains `Prose`.

### Tags and references

<!-- tersely-off[table]: each row pairs a part of the format with its kind and source. -->
| Part | Becomes | Scope | Source |
|---|---|---|---|
| The body and the descriptions of `@abstract`, `@deprecated`, `@note` and `@todo` | `Prose` | `Paragraph`, `Heading(level)`, `ListItem` or `BlockQuote` | [Tag list], [Markdown](../README.md#markdown) |
| The marker and name of a tag or directive | `Dropped` | | [Tag syntax] |
| The types, parameter or attribute names, option keys and defaults that precede a description | `Dropped` | | [Common tag syntaxes] |
| The descriptions of `@param`, `@attr`, `@attr_reader`, `@attr_writer`, `@option`, `@raise`, `@return`, `@yield`, `@yieldparam` and `@yieldreturn` | `Prose` | `Paragraph`, `Heading(level)`, `ListItem` or `BlockQuote` | [Tag list], [Markdown](../README.md#markdown) |
| The optional first-line title of `@example` | `Prose` | `Heading(1)` | [Example] |
| The indented body of `@example` and the code of `@!parse` | No block | | [Tag and directive lists] |
| The first-line signature of `@overload` or `@!method`, and the access mode and name of `@!attribute` | `Dropped` | | [Tag and directive lists] |
| The indented documentation of `@overload`, `@!method` and `@!attribute` | `Prose` | `Paragraph`, `Heading(level)`, `ListItem` or `BlockQuote` | [Multi-line tags], [Markdown](../README.md#markdown) |
| The values of `@api`, `@author`, `@private`, `@since` and `@version` | No block | | [Tag list] |
| The name of `@see` | No block | | [Tag list], [`DefaultFactory#extract_name_from_text`] |
| The description of `@see` | `Prose` | `Paragraph`, `Heading(level)`, `ListItem` or `BlockQuote` | [Tag list], [Markdown](../README.md#markdown) |
| A leading `(see Name)` and a reference in place of tag data | `Dropped` | | [Reference tags] |
| The name of `@!group` | `Prose` | `Paragraph`, `Heading(level)`, `ListItem` or `BlockQuote` | [`GroupDirective`], [Markdown](../README.md#markdown) |
| The arguments of `@!scope` and `@!visibility` | No block | | [Directive list] |
| The mode and name of `@!macro` | `Dropped` | | [Macros] |
| A macro definition's indented documentation and tags, read at the definition | `Prose` | `Paragraph`, `Heading(level)`, `ListItem` or `BlockQuote` | [Macros], [Markdown](../README.md#markdown) |
| The expansion variables of a macro definition: `$0`, `$1`, `${N-M}`, `$&` and `$*` | `Masked` | | [`MacroDirective`], `MacroObject::MACRO_MATCH` (`macro_object.rb:30`), [`MacroObject.expand`] |
| A variable after a backslash (`\$1`) | `Prose` | Inherited | [`MacroDirective`] |
| The data of an unknown tag or directive | `Prose` | `Paragraph`, `Heading(level)`, `ListItem` or `BlockQuote` | [Custom tags], [Places of prose](../README.md#places-of-prose), [Markdown](../README.md#markdown) |
| The braces around an object, URL or file reference, and the target when there is a title | `Dropped` | | [Customized YARD markup], [`HtmlHelper#resolve_links_in_text`] |
| The explicit title of that reference | `Prose` | Inherited | [Customized YARD markup] |
| The target of a reference without a title | `Masked` | | [Customized YARD markup] |
| An `include:` or `render:` reference | `Dropped` | | [Embedding docstrings] |
| A `!` before a brace reference, and the backslash that Markdown leaves of `\\` before it | `Dropped` | | [Customized YARD markup], [`HtmlHelper#resolve_links_in_text`] |
| The brace form after its escape | `Prose` | Inherited | [Customized YARD markup] |

<!-- tersely-on -->

- The reader expands no macro at a call, and no `include:` or `render:` reference.
- A `{` and a `}` in two blocks form no reference.
- In `\{Name}`, Markdown consumes the backslash first, so it is a reference.

### Markdown

The parts of the Markdown and the HTML of the body and of each description become what the [shared rules](../README.md#markdown) specify.
A reference and a macro variable inside that text become what the table above states.
Each `@overload`, `@!method`, `@!attribute` or `@!macro` with documentation of its own counts as a level, as a list and a block quote do.
A comment of more than 100 levels produces no block, as the [shared rules](../README.md#nesting) specify.
Markup of RDoc, such as `+code+`, `term::` or `= Title`, is text in Markdown.
The author of that markup is expected to write Markdown in its place.
The rule `markdown-dialect` reports the markup of RDoc.

## Patches

`blocks` in `commonmark.rs` reads the text with the converter that the formats of GFM share (`gfm::blocks_inside`).
It sets the extensions of a Markdown file.
It decodes no character reference in raw HTML.
After the Markdown conversion, `resolve_yard_braces` reads the references in braces in each block but an alt text.
`mark_macro_variables` in `docstring_parser.rs` reads the variables of a macro definition.
The table above states what they become.

## Quirks

- YARD 0.9.47 warns about the content of an unknown tag or directive and drops it (`create_tag` and `create_directive` of `DocstringParser` in `lib/yard/docstring_parser.rb`).
  The reader reads that data as `Prose`.

## Settings of a project

- `ruby = "yard"` under `[doc-formats]` enables the format for the files of Ruby.
- `[doc-comments.yard]` names the tags that the project adds.
  The reader does not read `.yardopts`.
  - `prose-tags` names a tag whose content is prose.
  - `code-tags` names a tag whose content is code.
  - `ignore-tags` names a tag whose content is not prose.
- The name of a tag contains ASCII letters, digits, `_` and `.`.
  The case of the name counts.
  The `@` or the `@!` before the name is optional.
  A tag or a directive of YARD, such as `param`, is an error of the configuration.
- [Tags of a project](../../../../docs/formats/index.md#tags-of-a-project) describes a name in two lists, and a label such as `Takes:`.
- Write code in a code span, in a fence, or in an indented block.
  The `+code+` of RDoc is text, and `markdown-dialect` reports it.
- No rule reads the content of `@api`, `@author`, `@private`, `@since` and `@version`.

[`RubyParser#on_comment`]: https://github.com/lsegal/yard/blob/v0.9.47/lib/yard/parser/ruby/ruby_parser.rb#L609
[`#insert_comments`]: https://github.com/lsegal/yard/blob/v0.9.47/lib/yard/parser/ruby/ruby_parser.rb#L688
[`#add_comment`]: https://github.com/lsegal/yard/blob/v0.9.47/lib/yard/parser/ruby/ruby_parser.rb#L759
[Disconnecting blocks]: https://rubydoc.info/gems/yard/file/docs/GettingStarted.md#disconnecting-comment-blocks
[custom DSL methods]: https://rubydoc.info/gems/yard/file/docs/GettingStarted.md#documenting-custom-dsl-methods
[directives]: https://rubydoc.info/gems/yard/file/docs/Tags.md#directives
[`DocstringParser#parse_content`]: https://github.com/lsegal/yard/blob/v0.9.47/lib/yard/docstring_parser.rb#L128
[`DocstringParser#parse`]: https://github.com/lsegal/yard/blob/v0.9.47/lib/yard/docstring_parser.rb#L112
[`DocstringParser#tag_is_directive?`]: https://github.com/lsegal/yard/blob/v0.9.47/lib/yard/docstring_parser.rb#L251
[tag guide]: https://rubydoc.info/gems/yard/file/docs/Tags.md#multi-line-tags
[`DefaultFactory#parse_tag_with_types`]: https://github.com/lsegal/yard/blob/v0.9.47/lib/yard/tags/default_factory.rb#L33
[Tag list]: https://rubydoc.info/gems/yard/file/docs/Tags.md#tag-list
[Tag syntax]: https://rubydoc.info/gems/yard/file/docs/Tags.md#tag-syntax
[Common tag syntaxes]: https://rubydoc.info/gems/yard/file/docs/Tags.md#common-tag-syntaxes
[Example]: https://rubydoc.info/gems/yard/file/docs/Tags.md#example
[Tag and directive lists]: https://rubydoc.info/gems/yard/file/docs/Tags.md
[Multi-line tags]: https://rubydoc.info/gems/yard/file/docs/Tags.md#multi-line-tags
[`DefaultFactory#extract_name_from_text`]: https://github.com/lsegal/yard/blob/v0.9.47/lib/yard/tags/default_factory.rb#L101
[Reference tags]: https://rubydoc.info/gems/yard/file/docs/GettingStarted.md#reference-tags
[`GroupDirective`]: https://rubydoc.info/gems/yard/YARD/Tags/GroupDirective
[Directive list]: https://rubydoc.info/gems/yard/file/docs/Tags.md#directive-list
[Macros]: https://rubydoc.info/gems/yard/file/docs/GettingStarted.md#macros
[`MacroDirective`]: https://rubydoc.info/gems/yard/YARD/Tags/MacroDirective
[`MacroObject.expand`]: https://rubydoc.info/gems/yard/YARD/CodeObjects/MacroObject#expand-class_method
[Custom tags]: https://rubydoc.info/gems/yard/file/docs/Tags.md#adding-custom-tags
[Customized YARD markup]: https://rubydoc.info/gems/yard/file/docs/GettingStarted.md#customized-yard-markup
[`HtmlHelper#resolve_links_in_text`]: https://github.com/lsegal/yard/blob/v0.9.47/lib/yard/templates/helpers/html_helper.rb#L594
[Embedding docstrings]: https://rubydoc.info/gems/yard/file/docs/GettingStarted.md#embedding-docstrings-include
