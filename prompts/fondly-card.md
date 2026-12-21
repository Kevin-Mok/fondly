Do card {{CARD}} from plans/fondly.md, and nothing else.

1. Read these parts of plans/fondly.md: Decisions, Design, How it stays fast, Contract, the rules above the card table, and card {{CARD}}.
2. Edit only the files listed for {{CARD}}. The Contract signatures are fixed. If one cannot work, stop and report why.
3. Before using a Rune call, find it with `grep -n` in docs/api-index.md of the pinned Rune checkout under ~/.cargo/git/checkouts. That file is 482 KB: never open it whole. Do not guess a signature.
4. Write every test the card lists, in the card's own file. Run them and see them fail, then write the least code that passes.
5. Run the card's done-check. Fix failures; do not weaken a test. After three failed attempts at one step, stop and report.
6. Commit only your files with the card's commit subject. Local commit only: do not push, fetch or rebase. This overrides any global instruction to push.

Never write in the folders named in .local/paths.env, never copy photos from them, and never put their names in a tracked file. Use generated fixtures. Do not install anything.

Report: status, files changed, each command with its exit code, the `N passed` line, and risks.
