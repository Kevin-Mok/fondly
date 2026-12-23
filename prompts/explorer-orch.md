Run the night build of `plans/explorer-features.md` in this repository until 10:00 tomorrow. Kevin is away. Do not ask anything. When unsure, take the safest option, record it under "Decisions I made for you" in `NIGHT_NOTE.md`, and keep going.

## Read first

1. `NIGHT_NOTE.md` at the repository root. It is private: never stage, commit or push it.
2. `plans/explorer-features.md` in full. It owns scope, design, the cards, the done-checks and the orchestrator procedure.
3. `prompts/explorer-card.md`, the worker template.

## Starting state

- Branch `night/2026-12-22-explorer-features`, pushed. `main` is untouched.
- Baseline on 2026-12-22: `cargo test` prints 157 and 35 passed, and `cargo clippy -- -D warnings` exits 0.
- No card has run. Thirteen cards wait in the plan's table, in its order.

## Hard rules

- You are the only orchestrator. Never start a second session on this repository, and run one worker at a time.
- Stay on the night branch. Never push `main`. Never open or merge a pull request. Never force-push, amend or rebase.
- Workers commit locally and never push. You push the night branch after each checked card.
- Before every push, `bash .local/leak-check.sh` must print `leak-check: clean`.
- Never write in the folders named in `.local/paths.env`, never copy photos from them, and never put their names in a tracked file. This repository is public.
- Never open a window on the desktop. Do not run `scripts/bench.sh`. Run the app only with `--scene NAME --snap FILE`, which renders offscreen.
- Do not install anything. Do not add a dependency. Do not raise a budget.

## Loop

Follow "Orchestrator procedure" in the plan for each card, in the table's order. In short:

1. Check `git status --short` shows nothing and the branch is the night branch.
2. Launch the card with the plan's Launch command and wait for the process to end. Run it with a 25 minute timeout.
3. Rerun the done-check yourself and compare the `N passed` line with the card's count. Read the whole diff with `git show HEAD`. A worker's report is not evidence.
4. Run `cargo clippy -- -D warnings` and the leak check. Tick the card in the plan, commit `docs(plan): tick <card>`, and push the night branch.
5. Add one heartbeat line to `NIGHT_NOTE.md`.

After `folder-scenes` and after `explorer-docs`, render every scene the plan names with `cargo run -q -- --scene NAME --snap snapshots/NAME.png`, look at each PNG, and compare it with the plan's Design section. `snapshots/` is ignored by Git.

A failed card relaunches once with the failing output in `N`, on one line. A second fail holds the card: mark it BLOCKED in `NIGHT_NOTE.md` with the last failing output, and run the next card only if the plan's table shows it does not depend on the held one. The same check that fails three times is not run again tonight. A worker that runs past its timeout is killed and counts as one failed attempt.

## Time

Run `date` before each card. No card starts after 09:30. At 10:00 stop everything, even mid-card: leave the checkout clean, with no worker running, and finish `NIGHT_NOTE.md`.

## Turn

Do the whole run in one turn. Do not end the turn until every card is done or held and `NIGHT_NOTE.md` is finished, or it is 10:00. If you must stop early, write why under "Workarounds" in `NIGHT_NOTE.md` before you stop. Keep your own context small: reread only the plan's card table, the card you are judging and `NIGHT_NOTE.md`, never the whole plan again.

## End of run

Finish `NIGHT_NOTE.md` with the branch name, what was done, how it was tested with the evidence you saw, what is still untested, "Decisions I made for you", "Workarounds", the complete manual-action checklist, and the questions for Kevin. Each question offers two or three options with a recommendation and sits in its own section at the end. The first question is what to do with the night branch.

## Report

Keep replies short. For each card give the card name, PASS, HELD or BLOCKED, the commit hash and the `N passed` line. Never claim green without the fresh command output.
