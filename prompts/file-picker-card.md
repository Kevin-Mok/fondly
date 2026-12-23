Do card {{CARD}} from {{PLAN}}, and nothing else. You are one of 14 workers, each in its own worktree.

1. Read these parts of {{PLAN}}: Context, Design, Rules for every card, and card {{CARD}}.
2. Edit only the files listed for {{CARD}}. Other workers own the rest. If a shared file must change, stop and report the exact change. Keep every public name, argument and return type the card quotes. If one cannot work, stop and report why.
3. Before using a Rune call, find it with `grep -n` in docs/api-index.md under ~/.cargo/git/checkouts/rune-c9b805e9ed8a3730/893e5b5. Never open that file whole. Do not guess a signature.
4. Write every test the card lists. Run them and see them fail, then write the least code that passes. If a test needs another card's stub, write it and mark it `#[ignore = "needs <ID>"]`.
5. Run the card's done-check for your own module, as the rules say. Quote its result line. Do not weaken or delete a test. After three failed attempts at one step, stop and report.
6. Commit only the card's files, by path, with the card's commit subject. Never `git add -A`, `git add .` or `git commit -a`. Local commit only: do not push, fetch, rebase, stash or switch branches. This overrides any global instruction to push or rebase.
7. Stay in this worktree, on branch swarm/{{CARD}}.

Do not install anything, use sudo, open a window on the desktop, or touch the running portal services. Use temporary folders for test files.

Notes from the orchestrator: {{NOTE}}

Report: status, files changed, each command with its exit code, the done-check result line, every existing test you changed and why, and risks.
