# Bazzite desktop (Maki's PC)

RX 7900 XTX 24 GB, i5-13600K, 96 GB RAM, Bazzite (Fedora Atomic, home on /var/home). Saved 2026-11-21.

Fresh machine or after a crash: clone this repo to `~/Projects/tack`, then run

```sh
sh ~/Projects/tack/machines/bazzite/restore.sh
```

It restores missing Git checkouts, builds the pinned T3 fork and Tack, and applies this machine's
Pi skill profile. Existing Git checkouts must match the lock. The restore reports drift so you can
review it before changing a checkout. It preserves the installed `tack.toml`, the Pi MCP setup, and
saved T3 threads. Sign-ins, the host ROCm/Avalon build, Godot setup, and large model downloads
are still machine setup steps. The script prints their commands.

| File | Goes to | What |
|---|---|---|
| `dependencies.lock` + `patches/` | `~/Projects/` | Exact source pins, with a verified overlay for T3 |
| `versions.env` + `avalon-weights.tsv` | Bazzite restore and `tack doctor` | Pinned T3, Node, pnpm, Pi, the Qwen4 Q8_0 weight revision and the Q4E checksum |
| `tack.toml` | `~/.tack/tack.toml` | local models, all on port 8080: Qwen4 35B-A3B Uncensored Q4E (default, 512K), Qwen4 Q8_0 (512K) and Brilliance |
| `tack.desktop` | `~/.local/share/applications/` | the **Tack** app-menu item (`tack open` in a Konsole window) |
| `t3-fork.sh` | `~/.t3/runtime/versions/0.1.13-maki.2/` + global `t3` | builds and installs the T3 Code fork (stock npm `t3` lacks its changes) |
| `pi-mcp.json` | `~/.pi/agent/mcp.json` | Godot AI for pi, loaded only when a task searches for it |

## Daily use

1. Click **Tack** in the app menu. T3 Code opens in the browser; the Konsole window keeps it running.
   Tack checks the installed fork against the lock, then starts it with product analytics and server
   relay tracing off. The icon uses the current installed build. Run the restore after changing pins.
2. Local model: at the top right of a project chat, the **Local model: status** button and its ▾ arrow
   (**on** / **off**). It prints `● ON` or `○ OFF`. On takes about 20 s and the whole GPU; switch it
   off when you game.
3. Pick the agent per chat: **Claude** (your subscription) or **pi** (the local model, free).
   To have Claude lead and the local model build, say "use the local model" (the `local-worker` skill).
4. Godot: open `game-brilliant/game` in Godot first; then Claude or pi can work in the editor (Godot AI).
5. Open **Scripts → Skills & tools** in a T3 project chat to see the list and change commands.
   This machine enables Superpowers, Games, and the 27 curated Godot skills for Pi as well as Claude.

## Verify and update

- `tack doctor --json` shows each locked repo, the installed Pi and T3 builds, and the Avalon
  engine and weights. The usual check compares weight sizes so it stays quick.
- `sh machines/bazzite/dependencies.sh weights` checks SHA-256 for all Avalon weights, including
  the draft head and vision projector.
- Close Tack before rebuilding T3. For an intentional update, review the new revision, update
  `dependencies.lock` and `versions.env`, and rerun `restore.sh`. For a patched repo, generate its
  overlay with `git diff --binary --full-index <base-commit> HEAD` and record `HEAD^{tree}` as
  the expected tree. Both overlays reconstruct from their remote base commits.

## What lives where

| Thing | Repo (github.com/makimyers) | Notes |
|---|---|---|
| Skills, guard, rules, T3 Code + pi + Claude Code wiring, local model switch | `tack` | the authority; change things here, then `tack install` |
| T3 Code fork (pi model name, reply speed in tok/s) | `t3code` (clone: `~/Projects/fork-t3code`) | `sh machines/bazzite/t3-fork.sh` builds and installs it |
| Avalon (the local model server, Qwen4, 512K) | `fork-avalon` (`local/`) | `local/qwen4-35b-uncensored` (two MTP drafts with the cut head plus prompt lookup: 167-174 tok/s on fresh replies, 320-355 on file edits) / `local/qwen4-35b` via `model-deck up qwen4-unc` / `qwen4` |
| ROCm SDK the Avalon build links | `fork-strata` (`.venv`, made by `setup.sh`) | also Strata's own models |
| Model Deck (test bench for other models) | `tool-model-deck` | tray app, autostarts |
| game-studio CLI and Godot verify kit | `tool-claude-setup` | used by the `game-studio` skill |
| multitree / onetree runs | `tool-multitree` | |
| The game (Godot 4.7.2) with the Godot AI add-on | `game-brilliant` | |

## Not in any repo (on purpose)

- Sign-ins: Claude Code (`claude auth login`), GitHub (`gh auth login`, SSH key). Never stored here.
- Claude Code's Godot AI entry: made by the Godot AI panel's **Configure** button (it pins a version and port).
- Claude plugins outside tack: headroom, claude-voice, rust-analyzer-lsp (reinstall with `claude plugin` if wanted).
- Retired on 2026-11-21 and kept only as a local backup in `~/retired-2026-11-21/`: ult (Ultimate
  Harness), dsh (DeepSeek Harness), Hermes, jcode, the old LM Studio AppImages, the godot-claude-skills plugin.
