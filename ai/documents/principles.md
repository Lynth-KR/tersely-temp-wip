Tersely requires Markdown documents to follow these principles.
The rules, the checks and the steps below serve them.

1. The author decides what a document says, because the author wrote it for a purpose that a polish does not know.
   A polish changes the form, and it leaves the content, the scope and the order of the sections and blocks to the author.
   A gap, a poor order or a claim that the code contradicts is reported to the user, and no agent fills or moves it alone.
2. Each sentence makes a claim, so it is a full sentence with a verb.
   A phrase or a label makes no claim, and a stop after a phrase does not make a sentence.
   A heading names a section, and a cell of a data table contains data, so they can be phrases.
3. The text allows only one reading, because a reader who must guess a condition or a strength can misuse what the document describes.
   A rewrite replaces each word, modal or hedge that allows two readings, and a claim states its condition.
   A rewrite never presents a guess as a fact to remove a modal or a hedge.
4. Every document uses one form, because no rule and no review reads a text that a layout hides.
   Prose is full sentences or the items of a list, never a table.
   Code goes in a fence or in backticks.
   A table stays only if its rows and columns contain data, between `tersely-off[table]` with a reason and `tersely-on`.
   A directive states why its text must stay outside a rule, and it never hides an error that a rewrite can fix.
5. A rewrite retains each claim and invents none, because a reader treats each sentence of a document as a fact.
   It uses no more words than its claims need.
   It retains the structure of the document: its blocks, its code, the targets of its links, its HTML and its hard line breaks.
   It adds structure only in two ways.
   It puts backticks around a name of code, a command, a path or a flag, and it adds a directive for a wrong finding.
   The truth outranks the form: no agent invents a fact or drops a claim to satisfy a rule.
   If a rule asks for a guess or for the loss of a claim, the agent leaves the text.
   A judge or the user decides.
6. A passing check proves only the form that the linter reads, because the linter cannot judge truth or meaning.
   A judge reads the final text of the whole scope, and not only the diff.
   It approves only a text that follows each principle, also where the change left an old fault in place.
7. The user is accountable for the documents.
   A new fact comes from the user, or in a review from the change that the commit contains.
   The fix of each claim that the code contradicts comes from the user.
   The user also decides whether each table stays as data or becomes a list or sentences.
