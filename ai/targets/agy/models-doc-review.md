This skill has two kinds of agent:

- `doc-checker` checks the claims of the scope against the code.
  It reads the code of each claim, so it costs more than the rewrite.
  Ask the user whether it runs.
  In Orca, recommend no model, because no measurement favors one.
  In Antigravity alone, present the model and effort options from `invoke_subagent`, and recommend none.
- `doc-rewriter` rewrites the prose by the rules.
  In Orca, recommend no model, because no measurement favors one.
  In Antigravity alone, present the model and effort options from `invoke_subagent`, and recommend none.
