---
name: ticket
description: "Do ONE ticket with `tack loop`: its own worktree, a worker model, an independent check, one repair, resume after a closed chat, pictures, a review branch. Use when the user types /ticket <ticket text or file> [check: <cmd>] [worker: <agent> <model>], /ticket status, /ticket resume, /ticket diff, or says \"loop this ticket\" or \"run this ticket\"."
---

# /ticket

The worker implements the ticket. You supply an independent check and `tack loop` runs it.

## /ticket <ticket text or file> [check: <cmd>] [worker: <agent> <model>]

1. Read `tack loop --help` once if you have not run it in this chat.
2. Write the ticket to `/tmp/ticket-<short-name>.md` (unless it is a file already): the change,
   its scope and the pass condition, in the owner's words.
3. Check: the owner's `check:`, else a test that proves this ticket if you can name one, else leave
   `--check` out (tack uses the project check: `game-studio.json` `verify`, else `./verify.sh`). If
   the ticket requests a missing check, prepare it in a temporary worktree with `mktemp -d`
   and `git worktree add --detach <dir> HEAD`.
   Write and commit only the acceptance test there. From the original checkout, start the loop with
   `--base <test-commit-sha> --check "<cmd>"`. Mark the test as supplied in the worker’s brief.
   Remove the temporary worktree with `git worktree remove <dir>` once the loop branch exists.
   Include `git show <test-commit-sha>` in the review. If no check is available or the pass
   condition is unclear, ask the owner before starting.
4. Worker: the owner's `worker:`, else this chat's own harness and model (Claude Code:
   `--agent claude --model <your model>`; pi: `--agent pi --model <your model id>`; Antigravity:
   `--agent agy --model <your model>`). "qwen" or "local" means `--agent pi --model qwen4`; tack
   switches it on if it is off. Slow or GPU-locked check: add `--no-worker-check`.
5. For a scripts-only ticket, pass `--final-check "<cmd>"` if an existing narrower gate covers the
   affected tools and the project allows it. Otherwise keep the project gate. Pass `--capture none`
   when the change cannot affect the screen. Include the selected flags when starting the loop:
   `tack loop /tmp/ticket-<short-name>.md --agent <a> --model <m> [--check "<cmd>"] --detach`
   then wait in slices under your tool’s time limit with `tack loop wait --timeout 500` until it
   exits 0 (passed) or 1 (stopped).
6. Report: the status line, the check results, the worktree, and the `next:` line. If it shows
   `pictures`, use the native file tools (Claude: Glob in the reported shots folder, then Read
   the matching base and candidate images). The guard blocks shell commands there. Say what
   changed on screen. Never merge; the owner reviews the `loop/<id>` branch.

Antigravity: run every `tack loop` command outside the terminal sandbox (the sandbox blocks the
local model and tack's records; `command(tack loop)` is already allowed).

## The other commands

- `/ticket status` → `tack loop status` (one ticket: `tack loop status <id> --log` for the failure).
- `/ticket resume` → `tack loop resume --detach`, then wait as in step 5 (after a closed chat, a
  stop or a crash; same worktree). `failed` and the owner wants one more try: add `--repairs 1`.
- `/ticket diff` → `tack loop diff` (the change, for review).
- `/ticket clean` → `tack loop clean <id> --branch` after the owner merged it; `--done` for all.
