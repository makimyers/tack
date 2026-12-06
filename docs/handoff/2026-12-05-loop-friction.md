# Handoff: friction in `/ticket` + `tack loop` on a small Brilliant ticket (5 December 2026)

The loop worked: one attempt, no repair, right code. But a ~40-line scripts-only ticket cost an owner
approval, a hand-written check, and about 20 minutes of waiting. Find out which of the five problems
below are real, and fix the ones that are in tack or the `/ticket` skill.

## The run

| What | Value |
|---|---|
| Project | `/var/home/maki/Projects/game-brilliant` |
| Ticket file | `/tmp/ticket-playable.md` |
| Ticket id | `ticket-playable-1205-181123` |
| Command | `tack loop /tmp/ticket-playable.md --agent claude --model claude-opus-5-5 --check "bash tools/verify/playable_test.sh" --base ticket/playable-check --detach` |
| Result | `passed`. Repair check exit 1 on base, exit 0 on the candidate. Final `tools/verify/all.sh` exit 0 |
| Branches | `loop/ticket-playable-1205-181123` (the change), `ticket/playable-check` (the test, written by hand) |
| Records | `~/.tack/loops/ticket-playable-1205-181123/` |

The ticket asked for `tools/verify/playable.sh`, `tools/play.sh`, and the check
`tools/verify/playable_test.sh`. The check did not exist yet.

## The five problems (each tagged per the evidence rule)

1. **A check the ticket itself creates is refused.** SEEN: the first start failed with
   `the check ... names tools/verify/playable_test.sh, which is not in 31e944e` /
   `fix: pass a check that exists at the base` (`src/ticket.rs:345`, `:353`, `:493`). The
   workaround was to write the test by hand, commit it on a new branch, and pass `--base`. That
   breaks the skill's "Never edit the code yourself" rule (`skills/ticket/SKILL.md`). It also left
   the main checkout on a side branch for a moment, which breaks Brilliant's "one project folder" rule.
   The rule is right: a worker must not write its own check. **The fix is open:** for example, the skill
   could say "if the check doesn't exist, the orchestrator writes it first", or tack could
   offer a `--write-check` step that commits the test before the worker starts.
2. **A new file in a guarded folder stops the run for review.** SEEN: status `review — the worker
   edited guarded check files (tools/verify/playable.sh)`. The file was new, not an edit. `touched_guarded`
   (`src/ticket.rs:1105`) treats `tools/verify/` as a prefix and matches any change under it. **OPEN:** is
   that right? The check could call a new file there, so guarding new files may be correct. Decide, then
   make the message say "added" or "edited".
3. **The final check is the whole project suite, even for a scripts-only ticket.** SEEN: `tools/verify/all.sh`
   ran after the ticket check passed. Two `tack loop wait --timeout 500` calls ran out before the third
   returned `passed`, so it took at least about 17 minutes. **OPEN:** the exact time is in the event log under
   `~/.tack/loops/ticket-playable-1205-181123/`. **To decide:** should the skill pass `--final-check` or a
   lighter gate when the ticket touches no game files?
4. **Pictures ran on a ticket that cannot change the screen, and the agent could not open them.**
   SEEN: `pictures ... (3 of the base, 3 of the candidate)`. Each `capture.sh` run is about 29 s, according to the
   older handoff. The skill's step 6 says to open the pictures with the Read tool. SEEN: `ls`/`cmp` on
   `~/.tack/loops/<id>/shots` was blocked by the hook `tack guard --harness claude`: "touches tack's
   own files". Either the guard should allow reading `shots/`, or `tack loop status` should copy the
   pictures somewhere the agent can read. Separately, the skill could pass `--capture none` when no game
   files change.
5. **The `next:` line is wrong for a tools-only change.** SEEN: it says
   `try it with godot --path .../game`. That doesn't apply when only shell scripts changed.

## What is not wrong

- The worker (Claude, Opus 5.5) got it right on the first try, and the code is small and correct (reviewed by eye in
  `tack loop diff`).
- `--approve-check-edits` resume worked first try.

## Rules

- Work in `~/Projects/tack`. Read `GOAL.md` and `docs/handoff/2026-12-05-ticket-loop.md` first.
- Do not edit Brilliant. Reproduce with a scratch repo and the fake worker in `tests/e2e.rs` (`loop_*`).
- Every fix gets an e2e test. Done means `./verify.sh` passes and the proof is in the report.
- Tag every claim SEEN, SOURCED or OPEN. Do not change the "worker can't write its own check" rule.
