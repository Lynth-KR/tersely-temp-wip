# `PHPDoc` comments in PHP

This reader reads the `DocBlocks` of PHP as the `PHPDoc` standard and the guide of `phpDocumentor` 3.10.0 describe them.
It reads them as `phpDocumentor` 3.10.0 does, with `ReflectionDocBlock` 5.6.7 and `phpstan/phpdoc-parser` 2.3.2.
It ports the split of a `DocBlock` and of its tags from `ReflectionDocBlock` 5.6.7.
It has a grammar of its own for the end of a type.
It parses the text with comrak 1.4.0 as CommonMark with the tables of GFM.
A project names the format with `php = "phpdoc"` under `[doc-formats]`, and the table of its tags is `[doc-comments.phpdoc]`.
Without that entry, a doc comment of PHP is a plain comment.

## What the reader derives from the source

`ReflectionDocBlock` is under the MIT license, and the reader ports these parts of `ReflectionDocBlock` 5.6.7:

- From `DocBlockFactory.php` it ports `stripDocComment`, `splitDocBlock`, `parseTagBlock`, `splitTagBlockIntoTagLines` and `filterTagBlock`.
  It follows `createInstance` in which tags it passes to the factories of `phpdoc-parser`.
- From `DocBlock/DescriptionFactory.php` it ports `create`, `lex` and `removeSuperfluousStartingWhitespace`.
- From `DocBlock/StandardTagFactory.php` it ports the pattern of a tag name, `tagHandlerMappings` and `extractTagParts`.
- It ports the `create` method of each tag class in `DocBlock/Tags` that reads its body with a pattern, and `TagWithType::extractTypeFromBody`.

For the reference of `@see`, `@uses` and `@covers`, it ports the pattern of `Fqsen.php` of `reflection-common` 2.2.0 and `FqsenResolver::resolve` of `type-resolver` 1.12.0.

For each tag that `parseTagValue` of `phpdoc-parser` 2.3.2 reads, the reader finds the end of the values with a grammar of its own.
The tags of `PHPStan`, Psalm and Phan, such as `@phpstan-param`, `@use` and `@phpstan-type`, are among these tags.
`@throws`, `@mixin` and `@deprecated` are exceptions, because the ported code reads them.
The grammar follows `TypeParser.php` and `PhpDocParser.php` of `phpdoc-parser` 2.3.2.

The reader parses each text with `comrak` 1.4.0, as cmark-gfm parses CommonMark with the tables of GFM (`config/services.yaml` of `phpDocumentor` 3.10.0).
The parts of Markdown become what the [shared rules](../README.md#markdown) specify.

## Which comments are doc comments

- A comment that starts with `/**` and a space, a tab, a carriage return or a line feed is a doc comment ([`DocComment`]).
  PHP 8.4 recognizes it the same way (`"/**"{WHITESPACE}` in `Zend/zend_language_scanner.l`).
- A `/**` that no `*/` closes is not a comment.
- A doc comment is a doc comment wherever it occurs, also where no element of the guide follows it ([Elements]).
- A doc comment after code on its line is a doc comment too.
- Of several doc comments before one element, the reader reads each.

## The text of a comment

The text is the part of the comment that remains after the ported `stripDocComment` and `splitDocBlock`, and each byte that they remove is `Dropped`.
`#@+` or `#@-` at the start of the text, with the line feed after it if any, is `Dropped` ([template marker]).

## The parts of a `DocBlock`

The text is a summary, a description and tags ([Sections], [PHPDoc]).
The ported code determines where each starts and ends, the name and the content of each tag, and the indent that a description loses.
The summary is plain text ([Summary]).
A line that ends with a `.` ends the summary, and the text after it is the description.
So a line break after a sentence of the summary changes the summary that `phpDocumentor` writes.
`one-sentence-per-line` still reports the line, so the author of the line decides where the summary ends.

## Values of a tag

The content of a tag is values and a description, or only one of them.
The ported code determines where each value ends and where the description starts.
For the tags that `phpdoc-parser` reads, except `@throws`, `@mixin` and `@deprecated`, the grammar of the end of a type determines these positions.
The reader does not read the inner structure of a value.
The description can start on a later line, and it is Markdown ([Tags][Tags: 53-tags]).
A body that the ported code rejects is an `InvalidTag`, and its body is `Prose` as written.
The grammar of the end of a type rejects no body.

## Inline tags

An inline tag is `{@` and a body up to the `}` that closes it ([inline tags]).
The ported `lex` determines where it starts and ends, and the ported tag code determines its values.
A match that the ported code rejects is `Prose` as written.

## Markdown

- A description is Markdown ([Description][Description: 52-description]).
- The summary and the values of a tag are not Markdown.

## What each part becomes

<!-- tersely-off[table]: each row pairs a part of the format with its kind and source. -->
| Part | Becomes | Scope | Source |
|---|---|---|---|
| The summary | `Prose` | `Paragraph` | [Summary] |
| A summary that is only `{@inheritDoc}`, in any case | `Dropped` | | [inheritdoc][inline inheritdoc] |
| The description | `Prose` | `Paragraph`, `Heading(level)`, `ListItem` or `BlockQuote` | [Description][Description: description], [PSR-5 Description], [Markdown](../README.md#markdown) |
| The name of a tag with its `@` | `Dropped` | | [Tags][Tags: tags] |
| The values of `@param`, `@var`, `@property`, `@property-read`, `@property-write`, `@global`, `@return`, `@throws`, `@throw`, `@mixin`, `@extends`, `@implements`, `@template-extends` and `@template-implements`, and of each other tag that `parseTagValue` reads, such as `@phpstan-param`, `@use`, `@phpstan-type` and `@phpstan-assert`: the type, `&`, `...` and the name, and the other values of the grammar of the tag | `Dropped` | | [param], [var], [property], [global], [return], [throws], [`tagHandlerMappings`] and `createInstance` of `ReflectionDocBlock` 5.6.7, `parseTagValue` of `phpdoc-parser` 2.3.2 |
| The signature of `@method`: `static`, the return type, the name, the template types and the parameters | `Dropped` | | [method] |
| The values of `@template` and its variants, such as `@template-covariant`: the name, the bound after `of`, `as` or `super`, and the default after `=` | `Dropped` | | `createInstance` of `ReflectionDocBlock` 5.6.7, `parseTemplateTagValue` of `phpdoc-parser` 2.3.2 |
| The description of those tags | `Prose` | `Paragraph`, `Heading(level)`, `ListItem` or `BlockQuote` | [param], [return], [method], [PSR-5 Tags], [Markdown](../README.md#markdown) |
| The version of `@deprecated`, `@since` and `@version` | `Dropped` | | [since], [version], [deprecated] |
| The description after the version, and the whole body of a `@deprecated` that has no version | `Prose` | `Paragraph`, `Heading(level)`, `ListItem` or `BlockQuote` | [deprecated], [since], [version], [Markdown](../README.md#markdown) |
| The starting line and the number of lines of `@source`, and the location, the starting line and the number of lines of `@example` | `Dropped` | | [source], [example] |
| The description after them, and the whole body of a `@source` that has no starting line | `Prose` | `Paragraph`, `Heading(level)`, `ListItem` or `BlockQuote` | [source], [example], [Markdown](../README.md#markdown) |
| The body of `@todo`, `@internal`, `@ignore`, `@final` and `@generated` | `Prose` | `Paragraph`, `Heading(level)`, `ListItem` or `BlockQuote` | [todo], [internal], [ignore], [final], [generated], [Markdown](../README.md#markdown) |
| The reference of `@see`, `@link`, `@uses` and `@covers` | No block | | [see], [link], [uses] |
| The body of `@used-by` | `Prose` | `Paragraph`, `Heading(level)`, `ListItem` or `BlockQuote` | [Places of prose](../README.md#places-of-prose), [Markdown](../README.md#markdown) |
| The description after the reference | `Prose` | `Paragraph`, `Heading(level)`, `ListItem` or `BlockQuote` | [see], [link], [uses], [Markdown](../README.md#markdown) |
| The body of `@author` up to the end of the address, and the whole body of `@license`, `@package` and `@subpackage` | No block | | [author], [license], [package], [subpackage] |
| The body of `@copyright` and `@category` | `Prose` | `Paragraph`, `Heading(level)`, `ListItem` or `BlockQuote` | [copyright], [category], [Markdown](../README.md#markdown) |
| The body of every other tag, such as `@phpstan-impure`, `@psalm-pure` and `@ORM\Column(...)`, and the text after `@api`, `@filesource`, `@inheritDoc` and `@inheritdoc` | `Prose` | `Paragraph`, `Heading(level)`, `ListItem` or `BlockQuote` | [Places of prose](../README.md#places-of-prose), [Markdown](../README.md#markdown) |
| The braces, the `@` and the name of an inline tag | `Dropped` | | [inline tags] |
| The target of `{@link}` and `{@see}` with no label | `Masked` | | [link][inline link], [see][inline see], [Masked](../README.md#masked) |
| The target of `{@link}` and `{@see}` with a label | `Dropped` | | [link][inline link], [see][inline see] |
| The label of `{@link}` and `{@see}` | `Prose` | Inherited | [link][inline link], [see][inline see] |
| The text of `{@internal}`, with its inline tags | `Prose` | Inherited | [internal][inline internal] |
| The location, the starting line and the number of lines of `{@example}` | `Dropped` | | [example][inline example] |
| The description of `{@example}`, and the body of an inline tag that the format does not read, such as `{@foo text}` | `Prose` | Inherited | [example][inline example], [Places of prose](../README.md#places-of-prose) |

<!-- tersely-on -->

## Patches

The reader adds these to the shared layer of Markdown:

- Each inline tag is one placeholder in the text that `comrak` reads.
  `fill_placeholders` returns the parts of the inline tag (`Reader::read_markdown`, `Reader::inline_tag_runs`).
- The reader does not pass to `comrak` the summary and the content of a tag that the ported code rejects.
  Each is one `Paragraph` of `Prose` as written (`Reader::push_plain_paragraph`).
  In the content of such a tag, a directive of Tersely in an HTML comment on a line of its own is not prose (`Reader::push_invalid_body`).

## Quirks

- `@global`, `@example` and `@license` have the values that the guide defines for them ([global], [example], [license]).
  The reader parses `@global` as `@var`, `@example` with `Example::create`, and the body of `@license` as a value.
- When a line follows the address in the body of `@author`, `Author::create` of `ReflectionDocBlock` 5.6.7 rejects that body.
  The guide assigns the tag only a name and an address ([author]), so that line is the whole value.
  The reader reads the lines after it as a description.
- A tag that the type resolver of `phpDocumentor` 3.10.0 rejects retains its values.
- The tags that `phpdoc-parser` 2.3.2 reads have their values also where `ReflectionDocBlock` 5.6.7 does not pass them to it.
- `phpdoc-parser` 2.3.2 stops at `covariant` inside a callable, as in `Closure(covariant Model): void $delete`, and reads the rest as the description.
  The reader reads the whole type.
- `phpdoc-parser` 2.3.2 rejects `get($id = null): ?Model` as a callable, so the `: ?Model` after the parameters of `@method` is the description there.
  The reader finds no method there and reads the whole body as the description.
- `phpDocumentor` 3.10.0 reads the content of a tag with bad syntax, such as `@param {int} $x`, whole as a description.
  The reader finds the end of the values in it as in a valid tag.
- `phpDocumentor` 3.10.0 reads `@template-covariant` with `TemplateCovariant` of `ReflectionDocBlock` 5.6.7, which treats the first word as the type and the rest as a description.
  The reader reads the tag with `parseTemplateTagValue` of `phpdoc-parser` 2.3.2, as `PHPStan` and Psalm read it.
  So a bound such as `of IdInterface` is not prose.

## Settings of a project

- `php = "phpdoc"` under `[doc-formats]` enables the format for the files of PHP.
- `[doc-comments.phpdoc]` names the tags that the project adds, such as `@phpstan-impure` or an annotation of Doctrine.
  - `prose-tags` names a tag whose content is prose.
  - `code-tags` names a tag whose content is code.
  - `ignore-tags` names a tag whose content is not prose.
- A name applies to a block tag and to an inline tag alike.
  The content of a block tag extends to the next tag.
- The name of a tag contains word characters, `-`, `\` and `:` (`REGEX_TAGNAME` of `StandardTagFactory`).
  The case of the name counts.
  The name has no `@` and no brace.
  In TOML, if a name contains a backslash, write it between single quotation marks, such as `'ORM\Column'`.
  A name that the format reads is an error of the configuration.
  The list below contains those names.
- [Tags of a project](../../../../docs/formats/index.md#tags-of-a-project) describes a name in two lists, and a label such as `Takes:`.
- Write code in a code span or in a fence.
  The summary is plain text, so the reader reads the text between backticks as prose there.
- No rule reads the content of `@license`, `@package` and `@subpackage`.

The names that the format reads are the tags of `parseTagValue` of `phpdoc-parser` 2.3.2 and these block tags:

```text
api author category copyright covers deprecated example extends filesource final generated global ignore implements inheritDoc inheritdoc internal license link method mixin package param property property-read property-write return see since source subpackage template template-covariant template-extends template-implements throw throws todo used-by uses var version
```

[`DocComment`]: https://github.com/php-fig/fig-standards/blob/master/proposed/phpdoc.md#3-definitions
[Elements]: https://docs.phpdoc.org/3.0/guide/references/phpdoc/basic-syntax.html#which-elements-can-have-a-docblock
[template marker]: https://github.com/phpDocumentor/ReflectionDocBlock/blob/5.6.7/src/DocBlockFactory.php#L223
[Sections]: https://docs.phpdoc.org/3.0/guide/references/phpdoc/basic-syntax.html#sections
[PHPDoc]: https://github.com/php-fig/fig-standards/blob/master/proposed/phpdoc.md#5-the-phpdoc-format
[Summary]: https://docs.phpdoc.org/3.0/guide/references/phpdoc/basic-syntax.html#summary
[Tags: 53-tags]: https://github.com/php-fig/fig-standards/blob/master/proposed/phpdoc.md#53-tags
[inline tags]: https://docs.phpdoc.org/3.0/guide/references/phpdoc/inline-tags/index.html
[inline inheritdoc]: https://docs.phpdoc.org/3.0/guide/references/phpdoc/inline-tags/inheritdoc.html
[Description: description]: https://docs.phpdoc.org/3.0/guide/references/phpdoc/basic-syntax.html#description
[PSR-5 Description]: https://github.com/php-fig/fig-standards/blob/master/proposed/phpdoc.md#52-description
[Tags: tags]: https://docs.phpdoc.org/3.0/guide/references/phpdoc/basic-syntax.html#tags
[param]: https://docs.phpdoc.org/3.0/guide/references/phpdoc/tags/param.html
[var]: https://docs.phpdoc.org/3.0/guide/references/phpdoc/tags/var.html
[property]: https://docs.phpdoc.org/3.0/guide/references/phpdoc/tags/property.html
[global]: https://docs.phpdoc.org/3.0/guide/references/phpdoc/tags/global.html
[return]: https://docs.phpdoc.org/3.0/guide/references/phpdoc/tags/return.html
[throws]: https://docs.phpdoc.org/3.0/guide/references/phpdoc/tags/throws.html
[method]: https://docs.phpdoc.org/3.0/guide/references/phpdoc/tags/method.html
[PSR-5 Tags]: https://github.com/php-fig/fig-standards/blob/master/proposed/phpdoc.md#53-tags
[since]: https://docs.phpdoc.org/3.0/guide/references/phpdoc/tags/since.html
[version]: https://docs.phpdoc.org/3.0/guide/references/phpdoc/tags/version.html
[deprecated]: https://docs.phpdoc.org/3.0/guide/references/phpdoc/tags/deprecated.html
[source]: https://docs.phpdoc.org/3.0/guide/references/phpdoc/tags/source.html
[example]: https://docs.phpdoc.org/3.0/guide/references/phpdoc/tags/example.html
[todo]: https://docs.phpdoc.org/3.0/guide/references/phpdoc/tags/todo.html
[internal]: https://docs.phpdoc.org/3.0/guide/references/phpdoc/tags/internal.html
[ignore]: https://docs.phpdoc.org/3.0/guide/references/phpdoc/tags/ignore.html
[final]: https://docs.phpdoc.org/3.0/guide/references/phpdoc/tags/final.html
[see]: https://docs.phpdoc.org/3.0/guide/references/phpdoc/tags/see.html
[link]: https://docs.phpdoc.org/3.0/guide/references/phpdoc/tags/link.html
[author]: https://docs.phpdoc.org/3.0/guide/references/phpdoc/tags/author.html
[license]: https://docs.phpdoc.org/3.0/guide/references/phpdoc/tags/license.html
[package]: https://docs.phpdoc.org/3.0/guide/references/phpdoc/tags/package.html
[copyright]: https://docs.phpdoc.org/3.0/guide/references/phpdoc/tags/copyright.html
[inline link]: https://docs.phpdoc.org/3.0/guide/references/phpdoc/inline-tags/link.html
[inline see]: https://docs.phpdoc.org/3.0/guide/references/phpdoc/inline-tags/see.html
[inline internal]: https://docs.phpdoc.org/3.0/guide/references/phpdoc/inline-tags/internal.html
[inline example]: https://docs.phpdoc.org/3.0/guide/references/phpdoc/inline-tags/example.html
[`tagHandlerMappings`]: https://github.com/phpDocumentor/ReflectionDocBlock/blob/5.6.7/src/DocBlock/StandardTagFactory.php#L83-L105
[Description: 52-description]: https://github.com/php-fig/fig-standards/blob/master/proposed/phpdoc.md#52-description
[generated]: https://github.com/php-fig/fig-standards/blob/master/proposed/phpdoc-tags.md#55-generated
[uses]: https://docs.phpdoc.org/3.0/guide/references/phpdoc/tags/uses.html
[subpackage]: https://docs.phpdoc.org/3.0/guide/references/phpdoc/tags/subpackage.html
[category]: https://docs.phpdoc.org/3.0/guide/references/phpdoc/tags/category.html
