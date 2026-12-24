# The labeled lines of the judgment of the shape

## What it measures

The judgment of the shape decides which lines of a plain comment contain a table and which contain code.
These labeled lines measure how often it is wrong, and the weights of its score of code are fitted on them.
The test `judge::fit` (`src/parse/judge/fit.rs`) fits the weights and the threshold on them, and writes `src/parse/judge/weights.rs`.
The test fails when that file is out of date.

## Why this way

- A score with weights, and no pattern by hand, decides what is code.
  A number such as the threshold then has a reason that the test writes next to it.
- The lines are from real comments of open-source projects, because invented lines miss the shapes that people write.
- Most comment lines are plain prose, so a sample at random contains few lines of code or of tables.
  The sample draws each stratum apart, and each line then weighs the share of its stratum in the corpus.
  A stratum reads no learned weight, so a refit does not change the strata and their counts.
  Four facts define it: a table by the projection or not, and an indent of 2 columns or more or not.
  The others are one of `(){}[];=<>` or not, and a common English word or a word past ASCII or not.
- The corpus counts distinct texts.
  A license header that thousands of files copy counts once, so it does not outweigh the rest.
- Each line is from a project whose license allows it in this repository.
  `REUSE.toml` names the projects of each file of `lines/`.
- Two labelers label each line apart.
  The one who decides a line where they differ does not see the output of the judgment.
  So the labels measure the judgment and do not follow it.

## How

### Files

- `lines/<license>.tsv` contains the labeled lines under that license.
  Each line has a header `# id<TAB>label<TAB>doc|plain<TAB>source<TAB>line`, and the rows of its run follow.
  The run is the rows of the comment around the line that reach the judgment without a blank row between them.
  `>` marks the labeled row, and `.` marks the other rows.
  The source names the project, its commit or version, and the path, such as `github.com/golang/go@<commit>:<path>`.
- `strata.tsv` contains the number of distinct texts of each stratum in the corpus.
- The labels are `prose`, `code`, `table`, `data` and `art`, as `tools/judge/spec.md` defines them.
  The fit reads `prose` and `code`, and the report of the projection reads all five.

### Add lines

The tools are in `tools/judge/`, and each one says how to run it at its top.

1. Write a file of projects: the folder of each project on your machine, its source with its commit, and its SPDX license, tab-separated.
   Keep that file outside the repository, because it contains the paths of your machine.
2. Build Tersely in release, and run `pool.py` on the projects.
   With `--config`, pass the configuration that names the doc formats of the projects.
   A doc comment that a doc reader reads never reaches the judgment.
   It writes the pool of the rows that reach the judgment, and the counts of the strata.
   With `--strata`, it writes `strata.tsv` too.
3. Run `draw.py` on the pool.
   It draws new lines for each stratum, and writes the batches that the labelers read.
4. Have two labelers label each batch apart, by `tools/judge/spec.md`.
   - A subagent of Claude receives a prompt such as "Read `tools/judge/spec.md` and follow it. The batch is `<batch>`, and the output is `<output>`."
   - `label_api.py` asks a model behind the chat API of OpenAI, such as a local model.
5. Run `merge.py` with the two outputs.
   It reports the agreement, and it writes `disagreements.md` for the lines that need a decision.
   Decide them in a file of `id<TAB>label`, and run `merge.py` again with `--decided`.
   It adds the lines to `lines/`, and it rewrites the part of `REUSE.toml` for them.
6. Run `UPDATE_GENERATED=1 cargo test --lib judge::fit`, and read the table of `weights.rs`.

### Pitfalls

- **License.**
  A project under another license stays out, and so does a file whose first lines name another license.
  A folder of bundled code, such as `third_party/` or `vendor/`, stays out too, because its license can differ from that of its project.
- **Repeats.**
  The pool counts each distinct text once, and `draw.py` skips a text that the set contains.
  Otherwise one copied header fills a stratum.
- **A look at the judgment.**
  Never change a label after you read what the judgment decided for its line.
  If a rule of `spec.md` changes, apply it to each line of the set that it covers.
  Do not apply it only to the lines that the judgment misjudges.
  A label that follows the judgment makes the measure agree with it.
- **A test set that guides a change.**
  The lines show the quality of the judgment only until someone tunes a change of the judgment on them.
  After such a change, draw new lines to measure it.
- **A comment after code.**
  A labeler who sees the line of source labels the code before the comment.
  `draw.py` puts the text of such a comment on a line `Comment text:`, and the labeler labels that text.
- **A new labeler.**
  Measure a model on lines that the set contains before it labels new ones.
  Compare its labels with those of the set: the share of lines where it agrees on prose or no prose, and on each label.
  A model with more errors than the others can serve as the second labeler, but not as both.
- **Strata.**
  `strata.tsv` depends on the projection of tables and on `judge::stratum`.
  After a change of either, run `pool.py --strata` again, so the counts follow the new strata.

## Results

The set contains 1,235 lines: 529 of prose, 347 of code, 176 of tables, 64 of data and 119 of art.
They are from 39 projects under MIT, BSD-3-Clause, Apache-2.0, MIT OR Apache-2.0 and Zlib.
The corpus of the counts in `strata.tsv` is 57,636 files of those projects, with 691,312 distinct texts that reach the judgment.
The configuration of the count named a doc format for Python, JavaScript, TypeScript, Ruby, C# and Swift.
So the doc comments of those languages reached their readers, and not the judgment.

The labelers of the first 1,391 lines were two subagents of Claude Sonnet 5.5 for 788 lines, and two of Claude Haiku 5.5 for 603.
The two Sonnet labelers agreed on 95.4% of their lines, and the two Haiku labelers on 93.5%.
On lines with a settled label, Haiku agreed on prose or no prose for 95.2% of them, and Sonnet for 97.2% and 98.3%.
Of these lines, 156 repeated the text of another line, and they were removed from the set.

The table of `weights.rs` contains the results of the score of code.
With the same features and lines, a logistic regression produced fewer wrong judgments than a decision tree, a random forest, gradient boosting and naive Bayes.
More lines barely changed its results, and they improved the trees.

The first 1,391 lines were drawn from strata that the judgment of an earlier commit defined.
Each line now weighs its stratum by `judge::stratum`, so the weights of those lines contain the bias of a sample from other strata.
