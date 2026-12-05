# Handoff: `/ticket` and `tack loop` (5 December 2026)

## What exists now

One ticket goes to a change that passed its check, without trusting the model's word.

| Piece | Where |
|---|---|
| `tack loop` (start, status, resume, diff, wait, clean) | `src/ticket.rs`, CLI in `src/main.rs` |
| `/ticket` slash command (pi: `/skill:ticket`), on for Claude Code, pi, Antigravity | `skills/ticket/SKILL.md` |
| goal-loop: task lists only, points single tickets to `/ticket` | `skills/goal-loop/SKILL.md` |
| User docs | `README.md`, section "One verified ticket" |
| Tests (10 loop e2e tests, all with a fake worker) | `tests/e2e.rs`, `loop_*` |

How a ticket runs: worktree `<project>/.worktrees/loop-<id>` on branch `loop/<id>` → the check runs on
the base (starting failure on record) → pictures of the base → the worker edits → tack commits and runs
the check → on failure the real output goes back for one repair → the project check (`game-studio.json`
`verify`, else `./verify.sh`) → pictures of the candidate → `passed`, `failed`, `blocked`, `review`,
`worker-failed` or `interrupted`. Records (prompts, worker logs, check logs, pictures) live in
`~/.tack/loops/<id>/`; agents cannot write there and `tack uninstall` keeps it. tack never merges or pushes.

## Use

```
/ticket Enter in the palette doesn't open the to-do. worker: pi qwen4
/ticket status        /ticket resume        /ticket diff        /ticket clean
```

Terminal: `tack loop ticket.md --agent pi --model qwen4 --check "<cmd>" --detach`, then
`tack loop wait`, `tack loop status <id> --log`, `tack loop resume <id>`, `tack loop diff <id>`,
`tack loop clean <id> --branch` after merging.

## Proven live (5 Dec 2026)

| Route | Result |
|---|---|
| `/ticket` from fresh Claude Code, pi and Antigravity chats (scratch repo, pi · qwen4 worker) | passed in all three |
| Repair: pi/qwen4, Claude Code, Antigravity workers on a fixture that fails attempt 1 | rejected, repaired, passed 2/2 |
| Brilliant: seeded `climb_drain` regression, `tools/verify/stamina.sh` then all 13 gates | passed (`loop/brilliant-stamina-*`) |
| Pocket: seeded palette regression, widget test then `./verify.sh` | passed (`loop/pocket-palette-enter-1205-152033`), 24+24 pictures |
| Chat closed mid-run, runner killed, new chat resumed in the same worktree | worked |
| qwen4 OFF at start | tack switched it on and went on |

## Fixed in other repos on the way (pushed to main)

- Pocket `6110601`: goldens failed on emoji pixels after Fedora's 25 Nov font update; emoji font pinned in
  `test/fonts/`, goldens re-rendered. `scripts/capture` for pictures. Swift tests in `verify.sh` run on a Mac
  only (MullowKit does not build on Linux). Pocket `5f40495`: timing tests take the best of 3.
- Brilliant `655c575`, `31e944e`: `tools/verify/capture.sh` (3 views on the GPU, 29 s), named in
  `game-studio.json` `capture`.
- Autorun `onetree` (`~/Projects/autorun-harness-main/bin/onetree`, not a git repo; backup
  `onetree.bak-2026-12-05`): gate runs before NO_LAND, failures exit 1, an existing branch resumes.

## Open

- Antigravity's Gemini models: quota out until about 9 December. Its Claude models work.
- Antigravity's terminal sandbox hides the local model and `~/.tack`; the skill tells it to run
  `tack loop` outside the sandbox, and `tack install` grants `command(tack loop)`.
- Review branches left for Maki: Brilliant `loop/brilliant-stamina-*`, `pilot/loop-stamina-base`;
  Pocket `loop/pocket-palette-enter-*`, `pilot/loop-palette-base`, `pilot/loop-palette-base-2`. Each fix
  undoes its seed, so nothing needs merging; drop them with `tack loop clean <id> --branch` and
  `git branch -D pilot/...`.
- The resume e2e test was flaky under load (a killed worker not yet reaped); fixed by treating zombies as
  dead and allowing 2 s, 80+ clean runs since.

## Next

Use `/ticket` on one real ticket in Brilliant or Pocket and watch whether the chat follows the skill.
