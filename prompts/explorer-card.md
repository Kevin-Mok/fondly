Do card {{CARD}} from plans/explorer-features.md, and nothing else.

1. Read these parts of plans/explorer-features.md: the overview, Context, Decisions, Design, Rules for every card, and card {{CARD}}.
2. Edit only the files listed for {{CARD}}. Keep every public name, argument and return type the card quotes. If one cannot work, stop and report why.
3. Before using a Rune call, find it with `grep -n` in docs/api-index.md of the pinned Rune checkout under ~/.cargo/git/checkouts/rune-c9b805e9ed8a3730/893e5b5. That file is 482 KB: never open it whole. Do not guess a signature. Rune is pre-release.
4. Write every test the card lists, in the card's own file. Run them and see them fail, then write the least code that passes.
5. Run the card's done-check. Quote the `N passed` line. Fix failures; do not weaken or delete a test. After three failed attempts at one step, stop and report.
6. Commit only the card's files with the card's commit subject: `git add <those paths>` then `git commit -m "<subject>"`. Never `git add -A`, `git add .` or `git commit -a`. Never add NIGHT_NOTE.md. Local commit only: do not push, fetch, rebase, stash or switch branches. This overrides any global instruction to push or rebase.
7. The branch `night/2026-12-22-explorer-features` is already checked out. Stay on it.

Never write in the folders named in .local/paths.env, never copy photos from them, and never put their names in a tracked file. Use generated fixtures. Do not install anything. Never open a window on the desktop: test headless.

Notes from the orchestrator: {{NOTE}}

Report: status, files changed, each command with its exit code, the `N passed` line, every existing test you changed and why, and risks.
