# Handoff: build Fondly with GLM 5.4 and one ds-1214-eco worker

Updated 2026-12-21 15:50 EST by the OpenCode GLM 5.4 orchestrator, session `ses_d65ab6622ffeh5sleEpYTmnhzJ`. Every claim was true then and may have changed. Check branches, commits and files before acting on them.

## Launch this session
- New orchestrator: OpenCode in fish, `cd ~/coding/fondly; and opencode -m zai-coding-plan/glm-5.4 --prompt "Read docs/handoffs/2026-12-21-glm-orchestrator.md and do the first open action."`
- Previous session: OpenCode, `ses_d65ab6622ffeh5sleEpYTmnhzJ`. The one before it was Claude Code, id `a3de62ad-d734-41c0-9c3f-7da0135fef0e`.
- Working directory: `~/coding/fondly`
- Reopen the oldest session: `claude --resume a3de62ad-d734-41c0-9c3f-7da0135fef0e`, run from the folder named `PHOTOS` in `.local/paths.env`

## Goal and Done Criteria
Goal: finish `plans/fondly.md` with GLM 5.4 orchestrating one worker (`opendesign/deepseek-v4.1-flash-eco`) at a time.
- DC1: all six C0 spike checks pass.
- DC2: cards S1 to S9 are ticked under Progress in the plan.
- DC3: Verification steps 1 to 7 in the plan pass.

## Constraints
- `plans/fondly.md` and `prompts/build-fondly.md` own scope, limits and method. Read them first.
- User's GLM limits: effort `low`, at most 15 turns and 50k context per session, and not Mon-Fri 01:00-05:00 Toronto time. Use one fresh session per card.
- The repo is public. Run `.local/leak-check.sh` before every push.
- Test windows take focus on the user's desktop. Ask before each batch and state the seconds; the last batches ran well past the 40 s agreed.

## Decisions
- The user approved the plan revisions, one worker at a time, no worktrees, and a public repo.
- The user agreed on 2026-12-21 that scrolling passes when the slowest 5% of frames take under 33 ms in both passes. This is now in C0 step 4.
- Launch workers with the plan's command, not the `handoff-sa` script: the script skips `prompts/fondly-card.md`, which holds the no-push rule.

## Current State
- `main` holds the contract stubs, which type-check, and one later commit with the second spike results in the plan.
- **S1 was launched** on 2026-12-21 at about 15:57 EST, in a detached `opencode run` with `opendesign/deepseek-v4.1-flash`. That ID is "DeepSeek V4.1 Flash (Go-Plus)" in `~/.config/opencode/opencode.json`; the user asked for it instead of eco. The log is `/tmp/opencode/s1-worker.log`. Nobody has checked the result.
- The user's request to run the worker is taken as permission for S1 to S3 to start while C0 is open. The plan text still says otherwise; confirm with the user before S2.
- First action for the next session: run `tail -n 40 /tmp/opencode/s1-worker.log`, `git log --oneline -3`, `git status --short` and `cargo test fsmodel`. Expected: a commit `feat: list folders and bookmarks` and `N passed` with N at least 6. Then read the diff, tick S1 under Progress with the commit and the `N passed` line, run `.local/leak-check.sh`, and push.
- Pushing to `origin` is disabled on purpose. The plan gives the orchestrator's push command.
- The spike source is in `.local/spike/` (ignored by Git). Its last build is `/tmp/claude-1000/s/622733363008/scratchpad/spike/target/release/spike`. It is under `/tmp`, so a reboot may remove it. A clean build takes about 6 minutes.

## Evidence and Failed Attempts
- DC1 — open — four checks pass. Scrolling and idle CPU still have no valid pass.
- Hidden display, 2026-12-21: every first pass has uploads over 8 ms (5 to 18, worst 26 to 106 ms) and every second pass has none. `SPIKE_AHEAD=1.5` gave the lower upload total for all three tile sizes. So `SPIKE_TILE=281 SPIKE_AHEAD=1.5` is the setting to test.
- Real desktop, same day: **not valid**, because i3 reported the window `_NET_WM_STATE_HIDDEN` when the scroll ended. Without mailbox: 297 frames, median 6.8 ms, slowest 5% 70.5 ms, max 154.9 ms; 3 uploads over 8 ms, worst 92 ms; `Present` over 16 ms on 15 frames; `Redraw` over 16 ms on 72 frames. With `RUNE_PRESENT_MODE=mailbox`: 0 redraws, and the log shows the window hidden from its first frame. Idle CPU read 0.4% over 10 s, but a hidden window draws nothing, so it does not count. Numbers are in C0 step 6 of the plan.
- Failure: desktop run invalid — Attempts: 1 — Cause: the window was hidden during the run, and the state was checked only once, at the end — Fix: `.local/spike/desktop-run.sh` samples the state every 0.5 s. It is written and passes `bash -n`, but has not been run.
- Failure: spike exits with a segmentation fault — Attempts: 1 — Cause: `process::exit` with live threads, only with `SPIKE_HOLD=0` on Xvfb, after the last measurement line — Fix: none needed. `SPIKE_HOLD=20` exits 0.
- Not done: `references/postmortems.md` in linux-config was not read for these two failures, because the context limit was near. The record exists only in the plan.
- DC2 — open — not started.
- DC3 — open — not started.

## Artifacts
- [Plan](../../plans/fondly.md): cards, contract, budgets, progress.
- [Orchestrator prompt](../../prompts/build-fondly.md) and [worker prompt](../../prompts/fondly-card.md).
- `.local/spike/xvfb-matrix.sh BINARY [TILES] [AHEADS]`: hidden-display matrix. Run once; works.
- `.local/spike/desktop-run.sh BINARY [TILE] [AHEAD] [VAR=value ...]`: one desktop run with idle CPU and hidden-window sampling. Not run yet.
- `.local/paths.env`: private test folders. Never copy its values into tracked files.

## Blockers
- C0 scrolling blocks S1 under the plan's own rule. S1 to S3 have no interface code, so they could run first, but only the user can relax that rule.
- A valid desktop run needs the user to leave the spike window in front for about 30 s per run.

## Ordered Next Actions
1. Owner: GLM — Action: ask the user for a desktop batch (one run, about 30 s, hard cap 45 s), then run `.local/spike/desktop-run.sh "<spike binary>" 281 1.5` — Expected: `hidden samples 0 of N`; a `scroll frames` line with p95 under 33 ms; idle CPU under 0.5% — Stop if: any sample is hidden (throw the run away), or p95 stays over 33 ms on a visible window. Then report the `stage` lines to the user and follow C0 step 5.
2. Owner: GLM, in the same batch if the user agrees to a second run — Action: the same command with `RUNE_PRESENT_MODE=mailbox` at the end — Expected: redraws above 0 and a lower p95 — Stop if: 0 redraws on a visible window. Report the mode as unusable here.
3. Owner: GLM — Action: when both open points pass, record the numbers in C0 step 6, tick C0 under Progress, then launch S1 with the plan's command, rerun its done-check, read the diff, tick Progress, push — Expected: `N passed` covers the card's tests — Stop if: a second attempt fails.
4. Owner: GLM — Action: repeat action 3 for each later card, in table order.

## Suggested skills
Call these with the Skill tool:
- `handoff-sa`: its checking and retry steps, not its launch script.
- `context-handoff`: when a session nears its limit.
- `postmortem-memory`: when a worker or check fails unexpectedly.
- `caveman`: chat replies; the user's default style. orch 1 1214 eco
