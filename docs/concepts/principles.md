# Principles

Tersely requires comments to follow these principles.
The rules, the checks and the skills serve them.
Each skill of Tersely for comments reads them before its steps, and so do its agents.
The skills for documents read principles of their own.
So a judge rejects a text that passes each check but breaks a principle, also where no rule names the way that it breaks.

1. A comment says what its reader cannot learn from the code that the reader sees, because a redundant line becomes outdated and obscures the warnings.
   The reader of an inline comment sees the code, and the caller who reads a doc comment sees only the name and the signature.
   So an inline comment contains a reason, a constraint, a warning, or an outside fact.
   A rejected alternative, a measurement or a failed attempt stays too, because it prevents the next reader from repeating the obvious approach.
   If the decision is unclear, the comment stays, because a lost warning costs more than a redundant line.
2. Each sentence makes a claim that a reader can check against the code, so it is a full sentence with a verb.
   A phrase, a label or the cell of a table makes no claim, and a stop after a phrase does not make a sentence.
   A filler verb around a restatement of the code makes no claim either, so such a sentence is a candidate for a deletion.
3. The text allows only one reading, because a reader who must guess a condition or a strength can break the code.
   A rewrite replaces each word, modal or hedge that allows two readings, and a claim states its condition.
   A rewrite never presents a guess as a fact to remove a modal or a hedge.
4. Every comment uses one form, because no rule and no review reads a text that a layout hides.
   Prose is full sentences or the items of a list, never aligned columns.
   Code goes in a fence or after a prompt.
   A directive states why its text must stay outside a rule, and it never hides an error that a rewrite can fix.
5. A rewrite retains each claim and invents none, because a reader treats each comment as a fact about the code.
   It uses no more words than its claims need.
   The truth outranks the form: no agent invents a fact or drops a claim to satisfy a rule.
   If a rule asks for a guess or for the loss of a claim, the agent leaves the text.
   A judge or the user decides.
6. A passing check proves only the form that the linter reads, because the linter cannot judge need, truth or meaning.
   A judge reads the final text of the whole scope, and not only the diff.
   It approves only a text that follows each principle, also where the change left an old fault in place.
7. The user is accountable for the comments.
   A new fact that the code does not show comes from the user.
   In an audit, each deletion and each contradiction is reported to the user too.
   The line `THE IMPLEMENTATION BELOW IS NON-OBVIOUS AND NEEDS A COMMENT EXPLAINING THE RATIONALE.` marks code whose reason no comment states yet.
   No agent changes its words.
   An agent deletes it only when it writes the reason that the user provided in its place, or when the user tells it to.
   A line break between its words is not a change, so the line can wrap to fit the length of a line.
