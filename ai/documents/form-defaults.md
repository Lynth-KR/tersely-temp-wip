The tersely defaults for documents:
- Full sentences, each with a verb and a stop at its end.
  A stop after a phrase does not make a sentence.
- A heading names a section, so it can be a phrase without a stop.
- Write a phrase as the full sentence that it means, and add no claim.
  For example, `Support for Windows and macOS.` under the heading of a tool becomes `The tool supports Windows and macOS.`.
- A list after a sentence that ends with a colon continues that sentence, so its items can be phrases without a stop.
  All items of one list end in the same way.
- An item that names a subject can contain a nested list with the full sentences about that subject.
- Never place prose in a table, because `table` reports every Markdown or HTML table and no rule of prose reads its cells.
  Rewrite a table of prose, such as descriptions or reasons, as a list or full sentences.
  An item can name its subject, and a nested list below it contains the full sentences about that subject.
  Retain a table only if its rows and columns contain data, such as numeric measurements or program output, and not prose.
  A cell of a data table can be a phrase.
  Place such a table between `<!-- tersely-off[table]: <reason> -->` and `<!-- tersely-on -->`, each on a line of its own.
  Change no text inside any table, including a table between `tersely-off[table]` and `tersely-on`, except a table change that the user approves.
  A rewriter leaves every table untouched because `--same-structure` does not compare cell text and changing a table alters document structure.
  The main agent proposes the fix and applies it only after the user approves.
- One fact per sentence, the condition before the statement, at most 25 words per sentence, and no two sentences on one line.
- Active voice where the document names the actor and the actor matters.
  A passive is correct if the document does not name the actor, or if the actor does not matter.
  It is correct too if the object matters more than the actor.
  Do not search the code for the actor, because a document that names what only the code shows becomes dependent on the code.
- Allowed modal verbs only (`can`, `will`, `must`).
- American spelling, no contractions, no semicolons, no em dashes, no idiomatic phrasal verbs.
  The check recognizes only a list of British spellings and phrasal verbs, so look for the others too.
- Use a short verb of Old English origin, such as `give`, `take`, `hold`, `keep`, `make`, `get`, `go`, `put` or `let`, only in its literal sense.
  Where such a verb is figurative or allows two readings, use the Latinate verb with the exact meaning.
  Examples are `contain`, `produce`, `accept`, `retain`, `obtain`, `place` and `remove`.
  A plain style does not require these short verbs, because a precise Latinate verb is clearer in a technical text.
  For example, `This list holds the names.` becomes `This list contains the names.`.
- `is not X` denies a classification, and `is no X` stresses an absence, so a classification uses `is not X`.
- English in ASCII.
  Backticks can contain a character outside ASCII.
- A name of code, a command, a path and a flag go in backticks.
- Each noun states which thing it names.
  A generic noun, such as `opener`, `closer` or `marker`, adds its thing, as in `comment opener`, `list marker` or `the opener of a level`.
  Add the thing only if the document specifies it.
- Retain the code, the targets of links and images, the HTML, the front matter and the hard line breaks as they are.
  The text of a link is prose, so it can change, but its target stays.
- The text of a heading changes only to fix an error, because a link can point to its anchor.
  If a link points to its anchor, or to the anchor of another heading that the change moves, the heading stays as it is.
  Its error is reported to the user, who decides whether to change the heading with each link to its anchor, or to retain the heading.
  The question names the links that a search of the repository finds.
  It also says that a search finds no link from outside the repository, such as one in a release note.
  A heading that the user retains receives a `tersely-ignore` directive, whose reason states that the user retains the heading for its links.
  Put that directive right after the last word of the heading, with no space before it.
  A space remains in the text of the heading, and a renderer can derive the anchor from that text.
- In Markdown, place a directive for one line as `tersely-ignore` after the text of its line.
  Every Tersely directive except `tersely-on` needs a rule list, a colon, and a reason of at least three words after the colon.
  `tersely-on` accepts no rule list and no reason.
  An example is `You should restart. <!-- tersely-ignore[modals]: the line quotes a style guide. -->`.
  A directive on a line of its own splits a paragraph, a list or a block quote.
  On a line that ends with a hard line break, put the directive before the two spaces or the backslash.
- A directive suppresses each finding of its rules on its line.
  So before you add one, fix each true finding of the rules that it names on that line.
  If a true finding of a rule remains there because its fix needs a fact, name no directive for that rule on that line.
  Then a wrong finding of that rule on that line remains too, until the user provides the fact.
- Join or break a line with a directive by hand only if each finding that the directive hides remains on its line.
  No other finding of its rules can move to that line either.
