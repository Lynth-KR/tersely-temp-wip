# Stage 2: Rewrite the prose

1. Find the current lines of each region by its documents and the place of its sections among the headings.
   Run `<the check command of the run> --min-severity suggestion <path>...` on the scope in the default format.
   Retain the output for each region, because the prompt of each manager contains it.
   If the run has a format check, run it on the same files, and retain its output for each region too.
2. Stage the files of the scope and the configuration files that you changed with `git add <file>...`.
   Then create the base with `base=$(git stash create)`, so that the agents check with the same configuration as you.
   If it prints nothing, use `HEAD` as the base.
3. Create a folder for the output of each region in the folder of the run.
4. Start one `doc-manager` agent for each region, all at once, with your model and your effort, or with the model that the user asked for.
   Start the prompt of each manager with this template:

   ```
   You are the manager of the rewrite of one region. Follow the instructions of your agent file.

   Region:
   <for each file: the path, lines <first>-<last>>
   Base: <the commit of the base>
   Rules:
   <the path of each rule document, or "tersely defaults">
   Check command:
   <the check command of the run>
   Format check:
   <the format check, or "none">
   Format output on the base:
   <the output of the format check on the files of the region from step 1, or "none">
   Terms:
   <the list of terms, or "none">
   Errors:
   <the errors of the region from step 1>
   Rewriters: <the model and the effort that the user chose>
   Output folder: <the folder of step 3>
   ```

5. When each manager reports, apply its patches to your files, one by one, with `git apply --3way <patch>`.
   If one reports a conflict, retain the approved text of each side, stage the file, and check it again.
   If the two cannot both stay, retain the text that you applied first, and report the other.
   A part with no approved change has no patch.
   Then find the lines of each region again by its documents and its sections, because a patch can move them.
   A patch can change the title of a heading, so find a section by its place among the headings too.
   Run the check command of the run on the files of each region.
   Each error in the lines of a region is one that its manager reports as remaining.
   Each hunk of its patches has a line in its `final.txt`.
   If not, return the region to its manager with what is missing.
6. Handle each item that a manager reports:
   - A hunk that still fails, or a sentence that still breaks a rule: fix the sentence yourself, or retain the old text.
   - A hunk whose meaning the manager cannot judge: judge it with the checklist below.
   - An error that needs a fact: record it for the question to the user.
   - A heading whose error stays because a link points to its anchor: record it for the user, as "The form" in `SKILL.md` says.
   - A `table` error: record it for the user, as "The form" in `SKILL.md` says.
7. Write the number of hunks that each manager approved and rejected to `stage2.txt` in the folder of the run.
   Add each item of step 6, with what you did about it.
   Then ask the user for each fact that an error needs, if any.
   Also ask the user about each heading with links to its anchor and each `table` error, if any.

The artifact is `stage2.txt`, the `final.txt` and the `verdicts.txt` of each region, and the answer of the user.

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
