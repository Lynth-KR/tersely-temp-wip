# Stage 3: Reduce the errors to zero

1. Apply each table decision of the user from Stage 2: wrap a data table, or write the list or sentences that the user approved.
   Read each document of the scope in its final text.
   The managers judged the regions, and you judge the scope again as its last reader.
   Fix each sentence that breaks a principle, the rules or the defaults, with the facts that the user provided.
   If a fix needs a fact that the document does not provide, record a question for the user.
   Note each sentence that you fix, with the principle or the rule that it broke, in `stage3.txt` in the folder of the run.
   These notes show what the managers missed, and a kind of fault that repeats shows a gap in the instructions of the manager.
2. Run `<the check command of the run>` on the files of the scope, and fix each error that you can fix with the available facts.
   Record each error that needs a fact for the questions of step 7.
   For those questions, also record the error of a heading that a link points to, as "The form" in `SKILL.md` says.
   For those questions, also record each undecided `table` error, as "The form" in `SKILL.md` says.
   If the run has a format check, run it on the same files.
   Fix each change that it reports and that `format.txt` does not report.
   Run the checks of this step again after each fix.
3. A warning or a suggestion marks a candidate.
   Change the text only if it breaks a rule.
4. If the suppressions file records more errors than remain, run `tersely check --prune-suppressions`.
5. Run `tersely check --same-structure <path>...` on the scope, so you know that only prose changed since `HEAD`.
   A place that it reports is one of these, or a mistake to undo:
   - A fix of a claim that the user provided in Stage 1
   - Backticks around a name of code, a command, a path or a flag that the old text contains as plain text
   - A `tersely-ignore` directive after the text of a line, for a wrong finding, with its rule and its reason
   - A `tersely-ignore` directive on a heading that the user retains for its links
   - A table wrapped in `tersely-off[table]` and `tersely-on`, or rewritten as a list or sentences, as the user approved

   The change to `[terms]` of the configuration is the one other change of the run.
6. Run the checks of the project for its documents.
   Examples are a build of the site, a check of the links and a test of the examples.
   If a check fails because of an edit of the run, undo that edit.
   The patch of a region contains the old text of each hunk of its manager.
   You know the old text of each edit of yours.
   Retain each fix of a claim from Stage 1, and each edit that the failure does not involve.
   Then run steps 2 to 6 again on the file of the undone edit, and do not repeat the change that failed.
7. If a question of step 1 or step 2 remains, ask the user only those questions.
   Then apply the answers, and run steps 2 to 6 again on the files that the answers change.
   Do not ask the user to review the whole diff.
   A review of hundreds of hunks becomes an approval without reading, and you read each document in step 1.
8. Write the report below to `report.md` in the folder of the run, include it in your reply, and end.
   The user can open the diff at any time.

## Report

In the final reply, name these things:

- The rule documents that you used, or that you used the defaults, and the list of terms that you wrote to the configuration
- The regions, and the models of the agents
- Whether a `doc-checker` ran, and each confirmed claim with the fix of the user
- The folder of the run, and the items that the managers reported
- The output of the last run of the check command of the run
- The sentences that you fixed in Stage 3, by region, with the principle or the rule that each broke
- The questions of Stage 3 and the answers of the user, or that no question remained
- The command that shows the diff, such as `git diff HEAD -- <path>...`
- Anything that you were not able to check

## The meaning checklist

A rewrite retains the meaning of the old text.
Each of these things stays as it was:

- A condition, a purpose and a cause.
  "So that" states a purpose, and "so" states a result.
  The cause and the effect are not swapped.
- A hypothesis.
  If a `would` states a hypothesis, state its condition with "If" or "Without" when the document specifies it.
  Otherwise retain the `would` and the hypothesis as they are.
  A `would` of a past habit stays.
  A quotation stays word for word.
  In indirect speech, the `would` stays, and so does the speaker, if the text names one.
  Do not turn a hypothesis into a fact or into a possibility.
- The strength of each claim.
  A possibility stays a possibility, a requirement stays a requirement, and a fact stays a fact.
  A word of frequency or likelihood, such as `usually`, `rarely` or `probably`, stays.
  A `should` about what the reader or a caller does states a requirement or advice.
  A `should` about the state of a program or a system states an expectation.
  A `should` becomes `must` only if it states a requirement.
  If it states an expectation, such as `The build should take a minute`, state the reason or the condition that makes it true.
  If it states advice, state the fact behind the advice.
  Do not turn an expectation or advice into a bare fact or a requirement.
- Each word of quantity, such as "every", "each", "all" and "only", and each negation.
- The actor of each action.
  A new subject, such as the subject of a passive that becomes active, names the actor that the document specifies.
  Check each new subject against that place in the document, and do not name an actor that the document does not specify.
- The thing that each pronoun, possessive and `the` with a noun points to.
  `This`, `that`, `these`, `those` and `such` point to a thing too, when they precede a noun or occur alone.
  A split, a new subject or a moved clause can point the word to another thing.
  You can write the name of the thing in place of the word, such as `the output of the build`.
  For example, after `The build writes a report to the cache.`, the sentence `Delete it to start again.` does not become `Delete the cache to start again.`, because `it` names the report.
- The relation between the parts of a sentence that you split.
  A connective, such as "because" or "so", retains it.
  No piece of the old sentence remains as a fragment.
- The thing that a sentence points to in another part of the document, such as `the steps above` or `the next section`.
  A rewrite that moves or splits the sentence retains it in a place where that thing is still above it or next to it.

Two changes look like fixes but change the meaning:

- A relative clause, such as `where two columns share their type`, narrows a noun.
  It is not a condition, so it remains after its noun.
- A sentence that states one relation between several things states one fact.
  Do not split it.
