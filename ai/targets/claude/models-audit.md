This skill has three kinds of agent:

- `comment-deleter` decides which sentences to delete.
  The choices are Opus 5.5 (high), Sonnet 5.5 (high or medium) and Gemini 4 Hydrogen (high).
  Recommend a stronger model for code that is hard to read.
  Examples are template metaprogramming, low-level optimization, mixed business logic, and a large graph of objects and states.
  In Orca, recommend Opus 5.5 and Gemini 4 Hydrogen, because deleters of different companies make fewer mistakes for the same reason.
- `comment-manager` judges the rewrites of one region in place of you, so it runs on your model and your effort.
  Do not ask about it, and use another model only if the user asks for one.
- `comment-rewriter` rewrites the comments of one part by the rules.
  The choices are Gemini 4 Hydrogen (low) and Haiku 5.5 (medium).
  Recommend neither, because no measurement favors one.
