This skill has two kinds of agent:

- `doc-checker` checks the claims of the scope against the code.
  It reads the code of each claim, so it costs more than the rewrite.
  Ask the user whether it runs, and recommend no model, because no measurement favors one.
- `doc-rewriter` rewrites the prose by the rules.
  Recommend no model, because no measurement favors one.
