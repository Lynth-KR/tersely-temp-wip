# Stage 4: Reduce the errors to zero

1. Run `tersely check --fix` on the files of the scope.
2. Read `git diff <the base of Stage 3>` and each final comment of the scope, together with the code next to it.
   Collect those comments and nearby lines from the current files after step 1, not from an earlier stage.
   Judge each claim as true or false for the code.
   Open the full code body whenever the nearby lines do not decide a claim.
   Open it also where a contradiction or decision from Stage 1 or Stage 3 can apply across regions.
   The managers judged each region on its own, and you judge the whole scope for cross-region consistency and remaining faults.
   Fix each comment that breaks a principle, the rules or the defaults, with the facts that the user provided.
   If a claim needs a fact outside the code or the intent of the project, record a question for the user.
   The question states what the code does, and asks only for the fact.
   For example: "The code retries up to two times: does the caller expect at most one retry?"
   A comment that the code contradicts, and a fix that needs a deletion, are questions for the user too.
   Note each comment that you fix, with the principle or the rule that it broke, in `stage4.txt` in the folder of the run.
   These notes show what the managers missed, and a kind that repeats shows a gap in the instructions of the manager.
3. For each item of `rationale.txt`, find its code by its file, its holder and its first line.
   Compare the lines of code without a comment after them.
   An item can state a place such as `1 of 2`.
   Then the holder must have that line as many times as the second number says.
   The code starts at the copy that the first number specifies, counted from the start of the holder.
   The code stays the same in an audit, so the first line is still there.
   If you find no such line, or a count other than the item states, note that in `rationale.txt`, and put no line.
   Do the same if you find more than one and the item states no place.
   If the user told you to delete the line of this item, put no line.
   If a comment of the final text states a reason for its choice, note it in `rationale.txt`, and put no line.
   - A line that step 3 added before can be there.
     If an answer of the user provided the reason, delete that line, with each line that it wraps to.
     Otherwise, leave the line, and record the question for the user whether the line stays.
   If the line of principle 7 already marks the same choice, also from another item, put no second line.
   Otherwise, put the line of principle 7 above that code.
   Write it as a comment of the file, on a line of its own, with the indent of the code.
   - If a comment block, a decorator or an attribute is right above the code, put the line above them.
   - Above a doc comment, leave a blank line between the two, so the line does not join the doc comment.
   - If no line above the code can contain a comment, such as above an `else` branch, put the line first inside its block.
   - If no place preserves the syntax and keeps each directive next to its code, note that in `rationale.txt`, and put no line.
     Examples are a suite of one line in Python and a macro that continues over several lines in C++.
   An item that receives no line, because you found no single copy of its code or no place for the line, is an unplaced item.
   It is not an unplaced item if a line of another item marks the same choice.
   Two unplaced items of the same choice form one unplaced item, with the holders, the lines, the places and the causes of both.
4. Run `<the check command of the run>` on the files of the scope, and fix each error that the facts at hand allow.
   Record each error that needs a fact for the questions of step 9.
   If the run has a format check, run it on the same files.
   Fix each change that it reports and that `format.txt` does not report.
   If a comment after code grows, the formatter can split the line of code.
   So shorten that comment or restore its old text.
   A line of principle 7 that step 3 added can still cause an error or a change of the format after a line break.
   Then record the question for the user whether the line stays, leave the line, and continue the other fixes.
   Run the checks of this step again after each fix.
   Stop when each remaining error and new change of the format originates from such a line, or from a line that the user retains.
   An error that waits on a question of step 9 can remain too.
5. A warning or a suggestion marks a candidate.
   Change the comment only if it breaks a rule.
   A finding of `needs-rationale` is a line of principle 7, so it stays.
6. If the suppressions file records more errors than remain, run `tersely check --prune-suppressions`.
7. Run `tersely check --comments-only <path>...` on the scope, so you know that only comments changed since `HEAD`.
   The change to `[terms]` of the configuration is the one other change of the run.
8. Run the tests of the project and the checks of its CI.
   Code or a tool can read a comment by its text, such as a marker that a script finds, and `--comments-only` does not see it.
   If a check fails because of an edit to a comment, undo that edit.
   A line of principle 7 that step 3 added is the exception: leave it, and record the question for the user whether the line stays.
   If the old text that you restore states the reason of code that such a line marks, record the same question.
   After an undo, run steps 4 to 8 again on its file, and do not make the edit that failed again.
9. If a question of step 2, 3, 4 or 8 remains, ask the user only those questions.
   First note in `rationale.txt` each answer about a line of principle 7, so that step 3 follows it.
   Then apply the answers, and run steps 3 to 8 again on the files that the answers change.
   If the user retains a line that fails a check, do not ask about it again, and name the failure in the report.
   Do not ask the user to review the whole diff.
   A review of hundreds of hunks becomes an approval without reading, and you judged each claim against the code in step 2.
10. Write the report below to `report.md` in the folder of the run, include it in your reply, and end.
    The user can open the diff at any time.

## Report

In the final reply, name these things:

- The rule documents that you used, or that you used the defaults, and the list of terms that you wrote to the configuration
- The paths of the audit
- The regions, and the models of the agents
- The deletions, who agreed to them, and the count of `rejected` deletions, which `deletions.txt` and `stage3.txt` list with their reasons
- The comments that the code contradicts, and what the user decided
- The folder of the run, and the items that the managers reported
- The output of the last run of the check command of the run
- The comments that you fixed in Stage 4, by region, with the principle or the rule that each broke
- The questions of Stage 4 and the answers of the user, or that no question remained
- The command that shows the diff, such as `git diff HEAD -- <path>...`
- The output of `<the check command of the run> --select needs-rationale --min-severity warning <path>...` on the scope
- Each unplaced item of `rationale.txt`: its file, choice and loss, and the holder, first line, place and cause of each of its reports
- The offer to resolve both lists with the `tersely-find-rationale` skill now
- Anything that you were not able to check

## The meaning checklist

A rewrite retains the meaning of the old text.
Each of these things stays as it was:

- A condition, a purpose and a cause.
  "So that" states a purpose, and "so" states a result.
  The cause and the effect are not swapped.
- A hypothesis.
  If a `would` states a hypothesis, state its condition with "If" or "Without" when the text or the code specifies it.
  Otherwise retain the `would` and the hypothesis as they are.
  A `would` of a past habit stays.
  A quotation stays word for word.
  In indirect speech, the `would` stays, and so does the speaker, if the text names one.
  Do not turn a hypothesis into a fact or into a possibility.
- The strength of each claim.
  A possibility stays a possibility, a requirement stays a requirement, and a fact stays a fact.
  A word of frequency or likelihood, such as `usually`, `rarely` or `probably`, stays.
  A `should` about what a person or a caller does states a requirement or advice.
  A `should` about the state of the program states an expectation.
  A `should` becomes `must` only if it states a requirement.
  If it states an expectation, such as `This should never happen`, state the reason or the condition that makes it true.
  If it states advice, state the fact behind the advice.
  Do not turn an expectation or advice into a bare fact or a requirement.
- Each word of quantity, such as "every", "each", "all" and "only", and each negation.
- The actor of each action.
  A new subject, such as the subject of a passive that becomes active, names the actor that the old text or the code specifies.
  Check each new subject against that place, and do not name an actor that neither specifies.
- The thing that each pronoun, possessive and `the` with a noun points to.
  `This`, `that`, `these`, `those` and `such` point to a thing too, when they precede a noun or occur alone.
  A split, a new subject or a moved clause can point the word to another thing.
  You can write the name of the thing in place of the word, such as `the result of insertAll`.
  For example, after `insertAll stops at the first key that repeats.`, the sentence `Its result is ignored here.` does not become `This constructor ignores its result.`, because `its` can name the constructor.
- The relation between the parts of a sentence that you split.
  A connective, such as "because" or "so", retains it.
  No piece of the old sentence remains as a fragment.

Two changes look like fixes but change the meaning:

- A relative clause, such as `where two columns share their type`, narrows a noun.
  It is not a condition, so it remains after its noun.
- A sentence that states one relation between several things states one fact.
  Do not split it.
