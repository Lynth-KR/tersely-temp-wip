The tersely defaults for documents:
- Full sentences, each with a verb and a stop at its end.
  A stop after a phrase does not make a sentence.
- A heading names a section, so it can be a phrase without a stop.
  A cell of a table can be a phrase too.
- Write a phrase as the full sentence that it means, and add no claim.
  For example, `Support for Windows and macOS.` under the heading of a tool becomes `The tool supports Windows and macOS.`.
- A list after a sentence that ends with a colon continues that sentence, so its items can be phrases without a stop.
  All items of one list end in the same way.
- An item that names a subject can hold a nested list with the full sentences about that subject.
- One fact per sentence, the condition before the statement, at most 25 words per sentence, and no two sentences on one line.
- Active voice where the document names the actor and the actor matters.
  A passive is correct if the document does not name the actor, or if the actor does not matter.
  It is correct too if the object matters more than the actor.
  Do not search the code for the actor, because a document that names what only the code shows ties itself to the code.
- Allowed modal verbs only (`can`, `will`, `must`).
- American spelling, no contractions, no semicolons, no em dashes, no idiomatic phrasal verbs.
  The check knows only a list of British spellings and phrasal verbs, so read for the others too.
- English in ASCII.
  Backticks can hold a character outside ASCII.
- A name of code, a command, a path and a flag go in backticks.
- Keep the code, the targets of links and images, the HTML, the front matter and the hard line breaks as they are.
  The text of a link is prose, so it can change, but its target stays.
- The text of a heading changes only to fix an error, because a link can point to its anchor.
  If a link points to its anchor, or to the anchor of another heading that the change moves, the heading stays as it is.
  Its error goes to the user, who decides whether to change the heading with each link to its anchor, or to keep the heading.
  The question names the links that a search of the repository finds.
  It also says that a search finds no link from outside the repository, such as one in a release note.
  A heading that the user keeps takes an `ignore` directive, whose reason says that the user keeps the heading for its links.
  Put that directive right after the last word of the heading, with no space before it.
  A space stays in the text of the heading, and a renderer can make the anchor from that text.
- In Markdown, put a new directive after the text of its line, as `ignore`.
  An example is `You should restart. <!-- tersely: ignore[Modals] the line quotes a style guide -->`.
  A directive on a line of its own splits a paragraph, a list or a quote.
  On a line that ends with a hard line break, put the directive before the two spaces or the backslash.
- A directive suppresses each finding of its rules on its line.
  So before you add one, fix each true finding of the rules that it names on that line.
  If a true finding of a rule stays there because its fix needs a fact, name no directive for that rule on that line.
  Then a wrong finding of that rule on that line stays too, until the fact comes.
- Join or break a line with a directive by hand only if each finding that the directive hides stays on its line.
  No other finding of its rules can come to that line either.
