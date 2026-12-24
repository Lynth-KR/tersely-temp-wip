Find the runtime of the session before you start an agent.
The session runs in Orca if it has the environment variable `ORCA_CLI_COMMAND` or `ORCA_TERMINAL_HANDLE`.
Otherwise it runs in Antigravity alone.

In Orca, follow the `orchestration` skill of Orca, and start each agent as a worker:

- Below, `<orca>` is the Orca CLI executable that the `orchestration` skill of Orca resolves.
- Pass `--agent` with the Orca agent id that runs the chosen model (such as `claude`), and pass `--effort` only with `--model`.
- Begin the spec with `Read {{target_dir}}/agents/<agent>.md and follow it.`, and then include the prompt.
- A worker sends its report with `worker_done`.
  When an agent file asks to report only `DONE`, the body of `worker_done` is `DONE`.

In Antigravity alone, start each agent as a subagent with `invoke_subagent`:

- Pass `TypeName: "self"`, `Workspace: "inherit"`, a distinct `Role`, and the `Model` that the user chose (or `"inherit"` when the agent uses your own model).
- Begin `Prompt` with `Read {{target_dir}}/agents/<agent>.md and follow it.`, and then give the prompt.
- Start independent agents in parallel in one turn, then end your turn without polling and wait for their completion messages.
