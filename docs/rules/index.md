# Rules

`tersely check` prints each finding with the ID of its rule.
`tersely rules` lists the rules with their severities, and `tersely rules RULE` prints the page of a rule.

Every rule applies to a project, and no setting disables one.
Tersely determines once which text is prose, and every rule reads that decision (see [How Tersely reads prose](../concepts/prose.md)).

The lists below show the default severity of each rule.
The settings `severity` and `per-file-severity` change it, except for `suppression` and `unreadable` (see [Settings of the severity](../configuration/severity.md)).

<!-- `UPDATE_GENERATED=1 cargo test --lib rules::page` writes the lists below. Do not edit them. -->

## Rules for prose

These rules check the prose of comments and of documents.

- [`ambiguity`](ambiguity.md) (`error`): A short form that leaves its meaning to the reader, such as `and/or`, `etc.` or `e.g.`.
- [`ambiguous-sentence-boundary`](ambiguous-sentence-boundary.md) (`warning`): A line that ends without a stop although the next word fits on it.
- [`anthropomorphism`](anthropomorphism.md) (`suggestion`): A phrase that describes code as a person, such as `wants to`.
- [`ascii`](ascii.md) (`error`): A character outside ASCII that is not in code.
- [`assistant`](assistant.md) (`error`): Chat-assistant voice.
- [`british`](british.md) (`error`): A British spelling outside an identifier.
- [`capital-start`](capital-start.md) (`error`): A sentence that starts with a small letter.
- [`ceremony`](ceremony.md) (`suggestion`): A phrase that announces an explanation, such as `Note that`.
- [`cliches`](cliches.md) (`warning`): An idiom that says nothing precise.
- [`code-name`](code-name.md) (`suggestion`): A name of code without the mark that its format has for code.
- [`contractions`](contractions.md) (`error`): A contraction.
- [`em-dash`](em-dash.md) (`error`): The em dash.
- [`empty-qualifiers`](empty-qualifiers.md) (`error`): An adjective that narrows nothing.
- [`fragment`](fragment.md) (`suggestion`): A short phrase that is not a sentence, next to a colon or after a parenthesis or conjunction.
- [`germanic-verb`](germanic-verb.md) (`suggestion`): A basic verb of Germanic origin with many senses, such as `hold`, `keep`, `take` or `make`.
- [`headers`](headers.md) (`suggestion`): A heading of a template.
- [`hedging`](hedging.md) (`suggestion`): A hedge, such as `arguably`.
- [`inline-html`](inline-html.md) (`error`): An HTML tag in a sentence that does not format a part of the sentence, such as `<pid>` or `<table>`.
- [`latin`](latin.md) (`suggestion`): A Latin word or a short form that English writes in full: `viz.`, `ergo`, `a.k.a` and `approx.`.
- [`line-length`](line-length.md) (`error`): A line that is longer than `line-length` in a comment, or than `document-line-length` in a document.
- [`markdown-dialect`](markdown-dialect.md) (`error`): Markup of a dialect in the prose of Markdown, such as a role of reStructuredText or an admonition.
- [`metaphor`](metaphor.md) (`error`): An analogy in place of a mechanism.
- [`modals`](modals.md) (`error`): A modal verb other than `can`, `will` or `must`.
- [`needs-rationale`](needs-rationale.md) (`warning`): The fixed line above code whose reason no comment states.
- [`negative-parallelism`](negative-parallelism.md) (`error`): The pattern `It is not just X, it is Y`.
- [`nesting-depth`](nesting-depth.md) (`error`): A text that nests more than 100 levels, from which Tersely reads no prose.
- [`one-sentence-per-line`](one-sentence-per-line.md) (`error`): Two sentences on one line.
- [`ordinals`](ordinals.md) (`warning`): `Firstly`, `secondly` or `thirdly`.
- [`overused`](overused.md) (`suggestion`): A word that generated text overuses.
- [`passive-voice`](passive-voice.md) (`suggestion`): A be-verb followed by a past participle.
- [`phrasal-verbs`](phrasal-verbs.md) (`error`): An idiomatic phrasal verb.
- [`please`](please.md) (`warning`): A courtesy word: `please` or `congratulations`.
- [`product-centric`](product-centric.md) (`suggestion`): A product that allows, enables, lets or permits a user.
- [`ranges`](ranges.md) (`warning`): A range that `from` or `between` introduces and a hyphen joins.
- [`repeated-word`](repeated-word.md) (`warning`): A function word that repeats right after itself.
- [`restates-code`](restates-code.md) (`error`): A comment that repeats the code.
- [`self-praise`](self-praise.md) (`error`): A comment that rates the code.
- [`semicolon`](semicolon.md) (`error`): A semicolon.
- [`sentence`](sentence.md) (`error`): Comment text without a stop at its end, or a list whose items end in two ways.
- [`sentence-length`](sentence-length.md) (`error`): A sentence of more than 25 words.
- [`table`](table.md) (`error`): A table in a document or a doc comment, which no rule of prose reads.
- [`terms`](terms.md) (`warning`): A name that the project replaces with its own term.
- [`timeless`](timeless.md) (`suggestion`): A word that dates the text: `currently` or `soon`.
- [`transitions`](transitions.md) (`suggestion`): A stock connective, such as `Moreover`.
- [`tricolon`](tricolon.md) (`suggestion`): Three adverbs or three comparatives in a row.
- [`vague-reasons`](vague-reasons.md) (`error`): A reason without the reason.
- [`vocabulary`](vocabulary.md) (`error`): A phrase that marks generated text.
- [`wordiness`](wordiness.md) (`suggestion`): A phrase of several words that a shorter form replaces.

## Rules for comments

These rules check only comments.

- [`aligned`](aligned.md) (`error`): A table in a plain comment, which no rule of prose reads.
- [`banner`](banner.md) (`error`): A banner comment.
- [`code-like-comment`](code-like-comment.md) (`error`): A plain comment that looks like code.
- [`comment-annotation`](comment-annotation.md) (`error`): A comment annotation, such as `TODO`, without its keyword in capitals, a colon, a blank and its text.
- [`cpp-line-comment`](cpp-line-comment.md) (`error`): A `/* */` comment on lines of its own in C++ or Objective-C.
- [`empty-comment`](empty-comment.md) (`error`): A comment without text on lines of its own, such as `//` alone, `/** */` or an empty docstring.
- [`exception-reason`](exception-reason.md) (`error`): A linter exception with no reason next to it.
- [`javadoc-markdown-in-html`](javadoc-markdown-in-html.md) (`error`): A code span or a fence of Markdown in a `/** */` comment of Java, where Javadoc reads no Markdown.
- [`malformed-doc-comment`](malformed-doc-comment.md) (`error`): A doc comment that its doc tool cannot read.
- [`marker-space`](marker-space.md) (`error`): A line comment whose text follows its marker without a blank, such as `//text` or `## text`.
- [`split-doc-comment`](split-doc-comment.md) (`error`): A doc comment that a plain comment, a blank line or an attribute splits.

## Rules for directives and files

These rules check the directives of Tersely and the files that the check found.

- [`suppression`](suppression.md) (`error`): An invalid directive of Tersely.
- [`unreadable`](unreadable.md) (`error`): A file that Tersely cannot read.
- [`unused-suppression`](unused-suppression.md) (`warning`): A rule in a Tersely directive that suppresses no finding.
