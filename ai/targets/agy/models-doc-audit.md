This skill has three kinds of agent:

- `doc-checker` checks the claims of one region against the code.
  In Orca, the choices are Opus 5.5 (high), Sonnet 5.5 (high or medium) and Gemini 4 Hydrogen (high).
  In Antigravity alone, present the high-capability model and effort options from `invoke_subagent`.
  Recommend a stronger model for code that is hard to read.
- `doc-manager` judges the rewrites of one region in place of you, so it runs on your model and your effort.
  Do not ask about it, and use another model only if the user asks for one.
  Pass `Model: "inherit"` in Antigravity alone.
- `doc-rewriter` rewrites the prose of one part by the rules.
  In Orca, the choices are Gemini 4 Hydrogen (low) and Haiku 5.5 (medium), and recommend neither because no measurement favors one.
  In Antigravity alone, present the lighter model and effort options from `invoke_subagent`, and recommend none.
