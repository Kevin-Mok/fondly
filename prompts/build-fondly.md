Build Fondly, a native dark photo browser and viewer for Linux X11, from plans/fondly.md.

Read plans/fondly.md in full first. It owns scope, contract, design, budgets and cards. If the code or a tool contradicts it, stop that card, state the conflict with evidence, and update the plan before continuing.

Order
1. Do card C0 yourself. Do not start another card until all six spike checks pass on the real desktop.
2. Run the cards in the table's order with one worker at a time, each a fresh process, using the launch command in the plan.
3. After each card, rerun its done-check yourself and read the full diff before starting the next one. A worker's report is not evidence. Check that the number of passing tests covers the card's list.
4. Push only after you have read the diff and run the leak search. Workers never push.

Method
- Look up every Rune call with grep in docs/api-index.md at the pinned revision before using it; the file is 482 KB, so never open it whole. Rune is pre-release, so memory of its API is unreliable.
- Write the failing test first.
- Judge the interface from rendered PNGs: snapshot every scene, look at it, and fix what differs from the Design section.
- Real previews are a hard requirement. Never ship a generic file icon as a fallback; find out why the file failed and extend the decode chain.
- When a budget fails, profile first and name the cause. Change one thing, then rerun scripts/bench.sh. Do not raise a limit to make it pass.

Limits
- Never write inside a photo folder. The only allowed change is moving a file to Trash after the user confirms in the app.
- Never commit or upload the user's photos, snapshots that contain them, or the folder names in .local/paths.env. This repo is public. Use generated fixtures.
- Ask before installing system packages, creating a GitHub repo or changing default apps.
- Leave out anything under "Not in version 1".

Finished means every Verification step in the plan has been run on merged main. Report each step with its command, exit code and measured value, then list what failed or was not checked.
