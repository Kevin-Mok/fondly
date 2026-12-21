# Handoff: build Fondly with GLM 5.4 and one ds-1214-eco worker

Written 2026-12-21 15:40 EST. Every claim was true then and may have changed. Check branches, commits and files before acting on them.

## Launch this session
- New orchestrator: OpenCode in fish, `cd ~/coding/fondly; and opencode -m zai-coding-plan/glm-5.4 --prompt "Read docs/handoffs/2026-12-21-glm-orchestrator.md and do the first open action."`
- Previous session: Claude Code, id `a3de62ad-d734-41c0-9c3f-7da0135fef0e`
- Working directory: `~/coding/fondly`
- Reopen the previous session: `claude --resume a3de62ad-d734-41c0-9c3f-7da0135fef0e`, run from the folder named `PHOTOS` in `.local/paths.env`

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
- Launch workers with the plan's command, not the `handoff-sa` script: the script skips `prompts/fondly-card.md`, which holds the no-push rule.

## Current State
- `main` holds the contract stubs, which type-check. No card has started.
- Pushing to `origin` is disabled on purpose. The plan gives the orchestrator's push command.
- The spike is in `.local/spike/` (ignored by Git). Its last build is `/tmp/claude-1000/s/622733363008/scratchpad/spike/target/release/spike`; a clean build takes about 6 minutes.

## Evidence and Failed Attempts
- DC1 — open — four checks pass; scrolling and idle CPU do not. Numbers and causes are in C0 step 6 of the plan.
- DC2 — open — not started.
- DC3 — open — not started.
- Failure: the grid drew no frames on the real desktop — Attempts: 3 — Cause: an old `DESKTOP_STARTUP_ID` made i3 open the window hidden — Fix: start it with `env -u DESKTOP_STARTUP_ID`.
- Not run: the comparison in action 1. The user stopped it, with no reason given.

## Artifacts
- [Plan](../../plans/fondly.md): cards, contract, budgets, progress.
- [Orchestrator prompt](../../prompts/build-fondly.md) and [worker prompt](../../prompts/fondly-card.md).
- `.local/paths.env`: private test folders. Never copy its values into tracked files.

## Blockers
- C0 scrolling blocks S1 under the plan's own rule. S1 to S3 have no interface code, so they could run first, but only the user can relax that rule.
- The plan gives no number for "scrolls smoothly". Proposed: slowest 5% of frames under 33 ms. The user has not agreed to it.

## Ordered Next Actions
1. Owner: GLM — Action: on a hidden display (`Xvfb :84 -screen 0 3840x2160x24`), run the spike from bash after `. .local/paths.env`, with `DISPLAY=:84 RUNE_CPU_FIRST=off SPIKE_FAKE=1 SPIKE_MODE=grid SPIKE_HOLD=0 SPIKE_PATH="$BIG"`, for `SPIKE_TILE` 281, 512 and 640 and `SPIKE_AHEAD` 0.5 and 1.5 — Expected: a `first pass` line giving uploads over 8 ms — Stop if: no `pass` lines print. Ignore `present` times there; the fake screen makes them slow.
2. Owner: GLM, after the user agrees — Action: run the best setting on the real desktop, with and without `RUNE_PRESENT_MODE=mailbox` (untested) — Expected: smooth scrolling and idle CPU under 0.5% — Stop if: neither helps; report, then follow C0 step 5.
3. Owner: GLM — Action: launch S1 with the plan's command, rerun its done-check, read the diff, tick Progress, push — Expected: `N passed` covers the card's tests — Stop if: a second attempt fails.
4. Owner: GLM — Action: repeat action 3 for each later card, in table order.

## Suggested skills
Call these with the Skill tool:
- `handoff-sa`: its checking and retry steps, not its launch script.
- `context-handoff`: when a session nears its limit.
- `postmortem-memory`: when a worker or check fails unexpectedly.
- `caveman`: chat replies; the user's default style.
