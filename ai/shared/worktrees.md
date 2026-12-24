Each agent that edits works in a worktree of its own, so agents can edit the parts of one file in parallel.

Stage the files of the scope with `git add <file>...`, and create a snapshot of the tracked working tree as the base:

```sh
base=$(git stash create)
```

`git stash create` writes that snapshot as a commit, and it changes neither the index nor the files.
If it prints nothing, neither the index nor the tracked files differ from `HEAD`, so use `HEAD` as the base.

- Outside Orca, create each worktree with `git worktree add --detach <folder outside the repository>/<part> "$base"`.
- In Orca, `worker-start` creates the worktree of each worker.
  Pass `--worktree new-child --base-branch "$base" --setup skip`.
  In the worker's prompt, write `Worktree: the folder where you start` and list each file path relative to the repository root.
  Read the created worktree path from the receipt, and read its branch name with `git -C <worktree> branch --show-current` before removing it.
