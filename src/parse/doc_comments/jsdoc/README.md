# JSDoc comments in JavaScript

This reader reads the doc comments of JavaScript as the site of JSDoc describes them ([jsdoc.app]).
Where the site is silent, it follows the source of [JSDoc 4.0.5].
It also reads the tags of the [JSDoc Reference] of the TypeScript handbook, which TypeScript reads in JavaScript files with `checkJs`.
Where the handbook and the site define one tag in two forms, the reader accepts both.
It parses the descriptions with comrak 1.4.0 as CommonMark with the tables of GFM.
A project names the format with `javascript = "jsdoc"` under `[doc-formats]`, and with `javascriptreact = "jsdoc"` for `.jsx` files.
A comment in a TypeScript file is read by the reader of TypeDoc, not by this one ([Doc comment formats](../../../../docs/formats/index.md)).

## What the reader derives from the source

JSDoc and TypeScript are under the Apache-2.0 license.
The reader has a grammar of its own, and it derives each of its rules from these sources:

- The margin from [`unwrap`] in `lib/jsdoc/doclet.js` of JSDoc 4.0.5, and the split at `@also` from [`handlers.js`].
- The parts and their bodies from [`toTags` and `fixDescription`] and from [`trim`] in `lib/jsdoc/tag.js`.
- The names of the block tags and their synonyms from [`definitions.js`].
- The end of a type from [`extractTypeExpression`], and the end of a name from [`splitName`].
- The inline tags from [`replaceInlineTags`] and [`resolveLinks`], and their labels from [`splitLinkText`] and [`extractLeadingText`].
- `parseImportTag`, `parseTemplateTag`, `parseSatisfiesTag` and `parseOverloadTag` in `parser.ts` of TypeScript 7.0.2.

## Which comments are doc comments

- `/**` opens a doc comment.
  `/**/`, `/***`, `/*`, `/*!` and line comments start plain comments ([JSDoc guide]).
- `/*!*` starts a plain comment too, as a comment that begins with `/*` does ([JSDoc guide]).
- An opener after code on its line starts a doc comment too.
- The reader reads each comment separately, and each place of prose in it separately.
  So two touching comments are two comments, and the reader reads a tag that a comment repeats at each place.

## The text of a comment

The opener, the margin of each line and the closer are `Dropped`.
The text before the first block tag is the main description.
A block tag starts a line ([Block and inline tags]), and its body runs to the next block tag.
`@also` starts another description.
Each description and each body is a separate text of Markdown.

The type of a tag is the braces right after the tag ([param], [type]).
For a tag with a name, it is also the braces right after the name.
A `{Type}` later in the text is prose.

An inline tag `{@name text}` occurs inside a description ([Block and inline tags]).
A label of `{@link}`, `{@linkplain}` or `{@tutorial}` is one of three texts ([Inline links], [Inline tutorials]).
It is the `[label]` before the tag, the text after a pipe, or the text after the first blank.

## Markdown

The reader parses the description of every tag that contains prose as Markdown, also where the plugin `markdown` of JSDoc does not ([Markdown plugin]).
So `@summary`, `@deprecated`, the words after a name and the caption of `@example` are Markdown too.
`comrak` parses the Markdown with the tables of GFM, and with no task list, no strikethrough and no linkify.
So the tildes of `~~text~~` remain text, and a bare URL is `Masked` ([shared rules](../README.md#masked)).

## What each part becomes

The parts of Markdown and of HTML become what the [shared rules](../README.md#markdown) specify.

<!-- tersely-off[table]: each row pairs a part of the format with its kind and source. -->
| Part | Becomes | Scope | Source |
|---|---|---|---|
| Main description and the bodies of `@description` (`@desc`), `@classdesc` and `@file` (`@fileoverview`, `@overview`) | `Prose` | `Paragraph`, `Heading(level)`, `ListItem` or `BlockQuote` | [JSDoc guide], [description], [classdesc], [file] |
| The bodies of `@deprecated`, `@summary` and `@todo` | `Prose` | Inherited | [deprecated], [summary], [todo] |
| The text of `@copyright`, `@since` and `@license` | `Prose` | Inherited | [copyright], [since], [license] |
| The descriptions of `@param` (`@arg`, `@argument`), `@property` (`@prop`), `@returns` (`@return`), `@throws` (`@exception`) and `@yields` (`@yield`) | `Prose` | Inherited | [param], [property], [returns], [throws], [yields] |
| Each block tag head, each type, name, default and separator dash | `Dropped` | | [Block and inline tags], [param], [type] |
| `@class` (`@constructor`), `@constant` (`@const`), `@member` (`@var`), `@module`, `@namespace` and `@typedef`: type and name | `Dropped` | | [class], [constant], [member], [module], [namespace], [typedef] |
| `@callback`: the name, one word | `Dropped` | | [callback] |
| Words after the type and name in these declarations | `Prose` | Inherited | [Places of prose](../README.md#places-of-prose) |
| The name of `@alias`, `@constructs`, `@event`, `@exports`, `@external` (`@host`), `@fires` (`@emits`), `@function` (`@func`, `@method`), `@interface`, `@lends`, `@listens`, `@memberof` (`@memberof!`), `@mixes`, `@mixin`, `@name`, `@requires` and block `@tutorial`: one word | `Dropped` | | [Block tag index] |
| The type in braces of `@implements`, `@augments` (`@extends`) and `@this`, or their name of one word when no brace opens the body, and the namepaths of `@borrows <that namepath> as <this namepath>` | `Dropped` | | [implements], [augments], [this], [borrows], [JSDoc Reference] |
| Words after that name, and the whole body when braces open the body of another tag with a name, as in `@alias {Foo}` | `Prose` | Inherited | [Block tag index], [Places of prose](../README.md#places-of-prose) |
| The declaration of `@import`: a default name, `* as name` or a list of names in braces, `from`, the module in quotes and the attributes after `with` or `assert` | `Dropped` | | [JSDoc Reference], `parseImportTag` in `parser.ts` of TypeScript 7.0.2 |
| The body of an `@import` that contains no declaration | No block | | [JSDoc Reference], `parseImportTag` in `parser.ts` of TypeScript 7.0.2 |
| The words after the declaration of `@import` | `Prose` | Inherited | [JSDoc Reference], `parseImportTag` in `parser.ts` of TypeScript 7.0.2 |
| The type in braces of `@template`, the names and `[name=default]` parts of its type parameters, and the dash after them | `Dropped` | | [JSDoc Reference], `parseTemplateTag` in `parser.ts` of TypeScript 7.0.2 |
| The words after the type parameters of `@template` | `Prose` | Inherited | [JSDoc Reference], `parseTemplateTag` in `parser.ts` of TypeScript 7.0.2 |
| The text of `@overload`, which no type or name precedes | `Prose` | Inherited | `parseOverloadTag` in `parser.ts` of TypeScript 7.0.2 |
| Values of `@access`, `@author`, `@default` (`@defaultvalue`), `@kind`, `@variation` and `@version` | No block | | [Block tag index] |
| The body of `@see` when it contains no blank, which is a namepath | No block | | [`@see`] |
| The body of `@see` when it contains a blank, which is free-form text | `Prose` | Inherited | [`@see`] |
| The type of `@enum`, `@type` or `@satisfies`, in braces | `Dropped` | | [enum], [type], [JSDoc Reference], `parseSatisfiesTag` in `parser.ts` of TypeScript 7.0.2 |
| Words after the type of `@enum` or `@satisfies` | `Prose` | Inherited | [enum], [Places of prose](../README.md#places-of-prose) |
| Text after a braced `@type`, including on later lines, and the text of an `@type` or `@satisfies` with no braces | `Prose` | Inherited | [type], [JSDoc Reference] |
| The `@also` separator | `Dropped` | | [`handlers.js`] |
| Bodies of `@abstract` (`@virtual`), `@async`, `@generator`, `@global`, `@hideconstructor`, `@ignore`, `@inheritdoc`, `@inner`, `@instance`, `@override`, `@package`, `@private`, `@protected`, `@public`, `@readonly`, `@static` and `@undocumented` | `Prose` | Inherited | [Block tag index], [Places of prose](../README.md#places-of-prose) |
| Bodies of the Closure tags `@define`, `@dict`, `@export`, `@externs`, `@final`, `@implicitcast`, `@modifies`, `@noalias`, `@nocollapse`, `@nocompile`, `@nosideeffects`, `@polymer`, `@polymerBehavior`, `@preserve`, `@record`, `@struct`, `@suppress` and `@unrestricted` | `Prose` | Inherited | [Configuring JSDoc], [Places of prose](../README.md#places-of-prose) |
| The body of an unknown block tag or the text of an unknown inline tag | `Prose` | Inherited | [Configuring JSDoc], [Places of prose](../README.md#places-of-prose) |
| The caption at the start of `@example`, inside `<caption>` and `</caption>`, when example code follows on a later line | `Prose` | `AltText` | [example] |
| The code of `@example`, up to the next tag | No block | | [example] |
| The braces, name and label delimiters of an inline tag, the backslash of an escaped `}`, and an inline label that a preceding label overrides | `Dropped` | | [Block and inline tags] |
| Inline link targets and tutorial names with no label | `Masked` | | [Inline links], [Inline tutorials] |
| Inline link targets and tutorial names with a label | `Dropped` | | [Inline links] |
| The chosen label of `{@link}`, `{@linkplain}` or `{@tutorial}` | `Prose` | Inherited | [Inline links], [Inline tutorials] |
| The label of `{@linkcode}` | `Masked` | | [Inline links] |

<!-- tersely-on -->

## Patches

The reader adds these to the shared layer of Markdown:

- Each inline tag is one placeholder in the text that `comrak` reads, and so is the label in brackets right before a link (`Reader::spans`).
  `fill_placeholders` returns their parts.
- The backslash of an escaped `}` in the content of an inline tag is a placeholder too.
  `fill_placeholders` returns the backslash as `Dropped`.
- Every block of the caption of `@example` receives the scope `AltText` (`PlaceOfProse::outer_scope`).

## Quirks

Where the site or the handbook and the code of JSDoc 4.0.5 or TypeScript 7.0.2 differ, the reader follows the site or the handbook:

- A block tag starts only after the blanks at the start of a line ([Block and inline tags]).
  `toTags` in `lib/jsdoc/doclet.js` also splits a line at a backslash and an `@`.
- The type of a tag is only the braces that open its body or follow its name ([param], [type]).
  `extractTypeExpression` uses the first brace of the whole text.
- A `\}` in the content of an inline tag escapes the brace ([Block and inline tags]).
  The expression of `regExpFactory` in `lib/jsdoc/tag/inline.js` ends the tag at the first `}`.
- `{@tutorial}` accepts the three labels of a link ([Inline tutorials]).
  `processTutorial` in `lib/jsdoc/util/templateHelper.js` accepts only `[label]`.
- The words after the type and the name of `@class`, `@constant`, `@member`, `@module`, `@namespace` and `@typedef` are prose ([class]).
  `definitions.js` treats some of them as the name, and `onTagged` of `class` treats them as `@classdesc`.
- The words after the name of `@alias`, `@exports`, `@mixes`, `@constructs`, `@requires` and the other tags with a name are prose ([Block tag index]).
  `definitions.js` treats the whole text as the name of some of these tags, such as `@alias`.
- Braces that open the body of `@callback` make the whole body prose ([callback]).
  `@callback {Type} name` is a form of JSDoc 4.0.5 and of Closure.
- The text of an `@type` or an `@enum` with no braces is prose ([type], [JSDoc Reference]).
  `onTagText` of `type` in `definitions.js`, and `parseTypeTag` and `parseEnumTag` of TypeScript 7.0.2, accept a type with no braces.
- The dash after the type parameters of `@template` is a separator ([JSDoc Reference]).
  `parseTemplateTag` in `parser.ts` of TypeScript 7.0.2 retains it in the description.

## Settings of a project

- `javascript = "jsdoc"` under `[doc-formats]` enables the format, and `javascriptreact = "jsdoc"` enables it for `.jsx` files.
- `[doc-comments.jsdoc]` names the tags that the project adds, as the plugins and the templates of JSDoc do.
  The reader does not read the configuration of JSDoc.
  - `prose-tags` names a tag whose body is prose.
  - `code-tags` names a tag whose body is code, such as `{@code true}`.
  - `ignore-tags` names a tag whose body is not prose, such as `@category`.
- A name applies to a block tag and to an inline tag alike.
- The name of a tag contains no blank and no brace, and its case does not count.
  The `@` before it is optional.
  A block tag of the standard dictionaries or of the TypeScript handbook, such as `param`, is an error of the configuration.
  So are `link`, `linkcode`, `linkplain` and `tutorial`, which JSDoc resolves as inline tags.
- [Tags of a project](../../../../docs/formats/index.md#tags-of-a-project) describes a name in two lists, and a label such as `Takes:`.
- Write code in a code span, in a fence, or in an indented block.
  The text of `@example` is code already.
  A line that opens with `@` starts a tag in a fence too, because JSDoc has no rule for a fence.
- No rule reads the text of `@access`, `@author`, `@default`, `@kind`, `@variation` and `@version`.

[jsdoc.app]: https://jsdoc.app/
[JSDoc 4.0.5]: https://github.com/jsdoc/jsdoc/tree/4.0.5
[JSDoc Reference]: https://www.typescriptlang.org/docs/handbook/jsdoc-supported-types.html
[JSDoc guide]: https://jsdoc.app/about-getting-started
[`unwrap`]: https://github.com/jsdoc/jsdoc/blob/4.0.5/lib/jsdoc/doclet.js#L85
[Block and inline tags]: https://jsdoc.app/about-block-inline-tags
[`definitions.js`]: https://github.com/jsdoc/jsdoc/blob/4.0.5/lib/jsdoc/tag/dictionary/definitions.js
[`toTags` and `fixDescription`]: https://github.com/jsdoc/jsdoc/blob/4.0.5/lib/jsdoc/doclet.js#L143
[`trim`]: https://github.com/jsdoc/jsdoc/blob/4.0.5/lib/jsdoc/tag.js#L32
[param]: https://jsdoc.app/tags-param
[type]: https://jsdoc.app/tags-type
[`extractTypeExpression`]: https://github.com/jsdoc/jsdoc/blob/4.0.5/lib/jsdoc/tag/type.js#L37
[`splitName`]: https://github.com/jsdoc/jsdoc/blob/4.0.5/lib/jsdoc/name.js#L574
[property]: https://jsdoc.app/tags-property
[`resolveLinks`]: https://github.com/jsdoc/jsdoc/blob/4.0.5/lib/jsdoc/util/templateHelper.js#L529
[`replaceInlineTags`]: https://github.com/jsdoc/jsdoc/blob/4.0.5/lib/jsdoc/tag/inline.js#L71
[Inline links]: https://jsdoc.app/tags-inline-link
[Inline tutorials]: https://jsdoc.app/tags-inline-tutorial
[`splitLinkText`]: https://github.com/jsdoc/jsdoc/blob/4.0.5/lib/jsdoc/util/templateHelper.js#L410
[`extractLeadingText`]: https://github.com/jsdoc/jsdoc/blob/4.0.5/lib/jsdoc/util/templateHelper.js#L532
[description]: https://jsdoc.app/tags-description
[classdesc]: https://jsdoc.app/tags-classdesc
[file]: https://jsdoc.app/tags-file
[deprecated]: https://jsdoc.app/tags-deprecated
[summary]: https://jsdoc.app/tags-summary
[todo]: https://jsdoc.app/tags-todo
[copyright]: https://jsdoc.app/tags-copyright
[since]: https://jsdoc.app/tags-since
[license]: https://jsdoc.app/tags-license
[returns]: https://jsdoc.app/tags-returns
[throws]: https://jsdoc.app/tags-throws
[yields]: https://jsdoc.app/tags-yields
[class]: https://jsdoc.app/tags-class
[constant]: https://jsdoc.app/tags-constant
[member]: https://jsdoc.app/tags-member
[module]: https://jsdoc.app/tags-module
[namespace]: https://jsdoc.app/tags-namespace
[typedef]: https://jsdoc.app/tags-typedef
[callback]: https://jsdoc.app/tags-callback
[Block tag index]: https://jsdoc.app/#block-tags
[implements]: https://jsdoc.app/tags-implements
[augments]: https://jsdoc.app/tags-augments
[this]: https://jsdoc.app/tags-this
[borrows]: https://jsdoc.app/tags-borrows
[`@see`]: https://jsdoc.app/tags-see
[enum]: https://jsdoc.app/tags-enum
[`handlers.js`]: https://github.com/jsdoc/jsdoc/blob/4.0.5/lib/jsdoc/src/handlers.js#L335
[Configuring JSDoc]: https://jsdoc.app/about-configuring-jsdoc
[example]: https://jsdoc.app/tags-example
[Markdown plugin]: https://jsdoc.app/plugins-markdown
