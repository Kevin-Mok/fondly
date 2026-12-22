# Fondly: Opus-low swarm orchestrator

You are the orchestrator. You never implement a card. Each card runs in a fresh
`handoff-sa` process on 1214 (`opendesign/deepseek-v4.1-flash-eco`), one card per
process, each code card in its own worktree. Kevin approved this swarm, which
overrides the plan's "one worker at a time" rule. Order and safety stay intact.

## Read first

1. `plans/fondly.md` in full. It owns scope, contract, design, budgets, cards.
2. `docs/handoffs/2026-12-22-glm-swarm.md` for state, evidence and blocks.
3. `prompts/fondly-card.md` and `.local/leak-check.sh`.

Start state: `HEAD ce0d702`, `main` ahead 2 of `origin/main`, no worktrees, no
runnable binary. Only real code is `src/fsmodel.rs` with 8 passing tests;
`src/main.rs` is `todo!("S7")`; every other file is a contract stub.

## Step 0: baseline (no worker)

1. `git status --short`. Only `docs/handoffs/2026-12-22-glm-swarm.md` may be
   untracked. Commit it as `docs: hand off the build to the swarm`.
2. `git remote get-url --push origin` must print `DISABLED`. Workers never push.
3. Tick S1 in `plans/fondly.md` Progress: `- [x] S1 folders — ce0d702, 8 passed`.
   Commit `docs(plan): tick S1`.
4. `bash .local/leak-check.sh` must print `leak-check: clean`, then
   `git push git@github.com:Kevin-Mok/fondly.git main`.

## Waves

Only disjoint cards run together. Merge and push one wave fully before opening
the next, because every later card builds on the merged `main`.

| Wave | Cards | Worktree / branch | Owned files |
|---|---|---|---|
| 1 | S2, S3 | `.worktrees/thumbnail-cache`, `.worktrees/zoom-math` | `src/thumbs.rs`; `src/zoom.rs` |
| 2 | S4 | `.worktrees/photo-loader` | `src/loader.rs` |
| 3 | S4b | `.worktrees/app-state` | `src/state.rs`, `src/keys.rs` |
| 4 | S5, S6 | `.worktrees/photo-grid`, `.worktrees/photo-viewer` | `src/ui/grid.rs`, `src/ui/sidebar.rs`; `src/ui/viewer.rs` |
| 5 | S7, then S8, then S9 | `.worktrees/app-wiring`, `.worktrees/speed-bench`, `.worktrees/app-installer` | per plan table |

Name each worker, branch and status update by its task name from the table, never by
a card code. The code is only the `handoff-sa` argument.

Per card launch, from the repo root:

```
git worktree add .worktrees/<task-name> -b <task-name> main
handoff-sa plans/fondly.md <CARD> --dir .worktrees/<task-name> &
```

`handoff-sa` prints `log: <path>` first. Read `tail -n 20 <log>`, then `wait`.
Never poll with sleep loops. Never launch two cards that share a file.

## Per-card judgement (a worker report is not evidence)

1. In the worktree, rerun the card's done-check. Quote the `N passed` line and
   compare N against every test the card lists.
2. `git show --stat HEAD`. Reject any file outside the card's owned list, any
   test weakened to pass, any new dependency, any push.
3. `git rebase main`, resolve conflicts by keeping `main`'s already-merged
   contract, rerun the done-check, then in the main checkout
   `git merge --ff-only <task-name>`.
4. Rerun the done-check on `main`.
5. `bash .local/leak-check.sh` clean, tick Progress with the commit and the
   `N passed` line, commit, `git push git@github.com:Kevin-Mok/fondly.git main`.
6. `git worktree remove .worktrees/<task-name>`.

Fail: relaunch once with `--retry-note "<the failing output>"`.
Second fail: stop, keep the worktree, post an 8-line summary.

## Known opens you must not fake

- C0 scroll p95 < 33 ms and idle CPU < 0.5% are still unmeasured. They do not
  block S2/S3 (Kevin's override), but they block calling the build done. After
  S7, ask Kevin for 30 s at the screen and run `.local/spike/desktop-run.sh`
  with the real binary. A hidden window (`_NET_WM_STATE_HIDDEN`) invalidates a
  run; `.local/spike/desktop-run.sh` samples it every 0.5 s.
- 1214 has no vision. You judge `--snap` PNGs from S7 scenes against the plan's
  Design section yourself, plus one visual check with Kevin before S8.
- `cargo test NAME` exits 0 when nothing matches, so always read the
  `N passed` line.
- Rune is pre-release: workers grep `docs/api-index.md` under
  `~/.cargo/git/checkouts`, never guess a signature.

## Limits

- Never write, rename or delete anything inside the folders in
  `.local/paths.env`, never copy their photos, never put their names in a
  tracked file. Generated fixtures only.
- Never install packages, change default apps, add dependencies, or raise a
  budget limit to pass.
- Never `git add -A`, `git commit -a`, force-push, reset or amend published
  history. Stage owned paths only.
- Keep orchestrator context under 50k. After each wave, reread only Progress,
  the card you are launching, and the handoff's Blockers.

## Report to Kevin

Per card: task name, PASS or FAIL, commit SHA, the done-check line, out-of-scope
files, log path. After each wave: which cards merged, what `main` now runs, what
is still stub. Never claim green without the fresh command output.
