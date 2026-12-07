# tack

One binary that installs and manages a coding-agent setup on Apple Silicon Macs and Linux (x86_64,
aarch64). Intel Macs are not supported: T3 Code ships no runtime for them.
T3 Code is the window, pi and Claude Code are the agents, and a shared kit of skills, a guard and a
few token-saving tools can be switched on or off per agent.

## Install

Maki's own desktop: `sh machines/bazzite/restore.sh` from a clone of this fork rebuilds the whole setup
(see [machines/bazzite/README.md](machines/bazzite/README.md)).

```sh
curl --proto '=https' --tlsv1.2 -fsSL https://raw.githubusercontent.com/makidatacity/tack/main/install.sh | sh
```

Or, from a clone, double-click `Install.command` in Finder (or run `./install.sh`). From a clone with
Rust installed it builds tack itself; otherwise it downloads the release binary and checks its
SHA-256 before running it.

You need `git` and Node.js 22.19 or newer. tack checks for both and prints the command to install
whatever is missing. Re-running the install is safe: it never flips a choice you made.

## Everyday commands

`tack` shows what is on, per agent, then the next step:

```
name             claude pi     description
guard            on     on     Blocks secret reads, force-push and rm -rf ~
rules            on     on     Always-on reply rules: short, plain, goal-first
goal-loop        on     on     Keeps working a task list until the checks pass
...
superpowers      on     off    group of 15 skills
mattpocock       8/39   8/39   group of 39 skills
...
context-mode     off    off    Keeps big tool output out of the context window
base: pi 0.80.3 (needs 0.84.3+), t3 missing, claude 2.1.327
next: tack doctor
```

Before the first install it starts with `not installed yet; this is what tack install will turn on`.
`tack list --all` shows each group member on its own row.
In T3 Code, open the project **Scripts** menu and choose **Skills & tools** to show the grouped list
and the commands to change it in the terminal. Type `/` in the chat composer to find skills for the
selected agent. Start a new agent chat after changing its skills.

`tack on` / `tack off` switch a component or a whole group. With no flag it applies to every agent
the component supports:

```
$ tack off goal-loop --pi
goal-loop: off for pi
$ tack on goal-loop --pi
goal-loop: on for pi
```

`tack doctor` prints only problems, each with one `fix:` line, then a count (exit 1 if anything
fails). `tack doctor --json` gives every check as JSON.

```
fail: pi: pi 0.80.3 (needs 0.84.3+)
  fix: tack install
fail: t3: t3 missing
  fix: tack install
warn: rtk: rtk missing
  fix: tack install
doctor: 56 ok, 1 warn, 2 fail
```

`tack open` starts T3 Code.

## One verified ticket: `tack loop`

`tack loop` takes one ticket to a change that passed its check, without trusting the model's word.
It cuts a worktree, runs a worker (pi, Claude Code or Antigravity), runs the check itself, sends the
real failure output back for one repair, and leaves the result on a `loop/<id>` branch for you.

From a chat (T3 Code, any of the three agents), type:

```
/ticket Enter in the palette doesn't open the to-do. worker: pi qwen4
/ticket status
/ticket resume
/ticket diff
```

In pi the command is `/skill:ticket`. Add `check: <command>` when the ticket has its own test;
without one the project check is used. The `ticket` skill turns these into the commands below.
From a terminal, in the project:

```
tack loop ticket.md --agent pi --model qwen4 --check "tools/verify/stamina.sh"   # start; shows worker, model, checks first
tack loop ticket.md --agent claude --model sonnet --check "..." --detach          # background; survives closing the chat
tack loop wait <id> --timeout 500      # wait for a background run (exit 0 passed, 1 stopped, 3 still running)
tack loop status                       # every ticket; `tack loop status <id> --log` for the failing output
tack loop resume <id>                  # after a closed chat, a stop or a crash: same worktree, same attempt count
tack loop diff <id>                    # the change from the base, for review
tack loop clean <id> --branch          # after you merged it: worktree, record and branch go
tack loop clean --done                 # every finished ticket's worktree and record (branches stay)
```

- **Worker and model:** `--agent pi|claude|agy` (default pi). `--model` is a local model id for pi
  (`qwen4`, from `tack model status`) or the harness's own model name (`sonnet`, `claude-sonnet-5-5-low`).
  A local model that is off is switched on first (its `up` command) and waited for, before the
  ticket starts and before each worker run.
- **Checks:** `--check` is the ticket's check, used for repair. The project check runs last on its own:
  `game-studio.json`'s `verify`, else `./verify.sh`, or `--final-check`. With no `--check`, the project
  check is the ticket's check. No check at all, or one that does not exist at the base, stops before
  any edit. Each check is run on the base first, so the starting failure is on record.
- **Pictures:** a project that names a picture command (`game-studio.json`'s `capture`, else
  `scripts/capture`, or `--capture "<cmd>"`) gets pictures of the base and of a passing candidate in
  the ticket's `shots/` folder. The command writes into `$TACK_SHOTS`. `--capture none` skips them.
- **Outcomes:** `passed`; `failed` (still red after the repair: the work stays, `--repairs 1` on resume
  grants one more); `blocked` (the ticket check passed but the project check failed; it says whether it
  also fails at the base); `review` (the worker edited the check or its expected results);
  `worker-failed`; `interrupted`.
- **Where things are:** the worktree is `<project>/.worktrees/loop-<id>` on branch `loop/<id>`; the
  prompts, worker logs, check logs and pictures are in tack's `loops/<id>/` folder, which agents
  cannot write, and which `tack uninstall` keeps. tack never merges or pushes.
- **Antigravity:** `tack install` (with the guard on for agy) adds `command(tack loop)` to
  Antigravity's permission grants, so a chat can start tickets without a prompt. Other `tack`
  commands still ask.

## On by default

- Both agents: `guard`, `rules`, `craft-gate`, `craft`, `goal-loop`, `ticket`, `onboard`, `wrap`, `capture`, `breakdown`,
  `multitree`, `i-have-adhd`, the default members of the `mattpocock` group, `rtk`.
- Claude Code only: `one-thing`, `security-audit`, `local-worker` (hands tasks to the local model),
  the `superpowers` group (it adds about 1,200 prompt tokens in pi; `tack on superpowers --pi` turns
  it on there), the `games` group (game-studio, adventure-level-design, playcap-review) and 27 of the
  59 `godot` skills (GodotPrompter: GDScript, scenes, physics, cameras, shaders, testing...; the C#,
  mobile, multiplayer, XR, web, 2D and named-addon ones stay off until `tack on <name>`).
- Off until you turn them on: `context-mode`, `web-scrape`, `impeccable`, `skillevaluator`, `tgrep`
  (pi only; installed through Homebrew, wiring it into pi is a manual step that `tack on tgrep`
  prints).
- The `bank` group: 20 extra skills (API and database design, Python, e2e tests, UI/UX, read-aloud,
  ...), off everywhere and never fetched while off, so they cost nothing. `tack list --all` names
  them; `tack on <name>` switches one on.
- T3 Code shows Claude Code and pi; Codex is switched off. pi sessions started from T3 Code run
  without T3 Code's own tools (previews, issues, starting other threads): they add about 16,000
  prompt tokens, too much for a local model. To get them back, clear pi's "Launch arguments" in
  T3 Code's provider settings.
- Base tools: `pi`, `t3` (installed by tack), `claude` (detected only; install it and sign in
  yourself).

## A local model in pi

Name one local model in `~/.tack/tack.toml` and tack makes it pi's default and gives you a switch:

```toml
[local_model]
name = "Qwen3.8 Flash-Next · Avalon fast"
up = ["/path/to/avalon-fast", "up"]     # starts the server and returns; safe when it is already up
down = ["/path/to/avalon-fast", "down"] # stops it (optional)
base_url = "http://127.0.0.1:8080/v1"
model = "qwen3.8-flash-next-avalon"     # the id the server answers with on /v1/models
context = 131072
```

`tack install` adds a `tack-local` provider to `~/.pi/agent/models.json` and makes it pi's default
in `~/.pi/agent/settings.json` (other providers and settings stay; each file is copied to
`~/.tack/backup/` before tack's first edit). It also puts **Local model: status / on / off** in
T3 Code's scripts menu for every project. They run `tack model status|on|off`, which prints
`● <name>: ON` or `○ <name>: OFF`. The model loads only when you switch it on.

Without a `[local_model]`, set pi's model yourself. For LM Studio, add a provider with
`"baseUrl": "http://127.0.0.1:1234/v1"` and the id `lms ls` prints, and set the model's context
length in LM Studio to at least 32,000: LM Studio's own default (8,192 seen) runs out after a few
steps. With tack's defaults pi sends about 3,000 tokens before your first message.

## How toggling works

A skill that is on is a symlink from `~/.claude/skills/<name>` or `~/.pi/agent/skills/<name>` into
`~/.tack/store/`. Off removes the link; your choices live in `~/.tack/state.toml`.

tack only removes links that point into `~/.tack`. A file or link of the same name that is not
tack's is left alone and shown as `exists (not tack's)`.

## The guard

The guard runs before every tool call in Claude Code (a PreToolUse hook in
`~/.claude/settings.json`) and in pi (`~/.pi/agent/extensions/tack-guard.ts`). It blocks:

- reading, writing or listing credential paths (`~/.ssh`, `~/.aws`, `~/.gnupg`, `~/.config/gh`,
  `~/.netrc`, `~/.npmrc`, Docker and kube configs, agent login files) and `.env` files
  (`.env.example`, `.env.sample` and `.env.template` are allowed);
- shell commands that name those paths, read the macOS keychain, force-push, or `rm -rf` `/`, `~`
  or `$HOME`;
- writes to tack's own files (`~/.tack` and the pi extension), so an agent cannot switch the guard
  off there. `~/.claude/settings.json` is not protected, because you edit it through the agent.

If the tack binary is missing or crashes, both agents block the call rather than let it through.

It is a pattern-matching deny list, not a sandbox. A command that hides a path (built from
variables, encoded, or run through a script file) gets past it. Treat it as a seatbelt against
mistakes, not a defence against a hostile model.

## Always-on rules

`rules` puts one marked block with the text of `assets/rules.md` into `~/.claude/CLAUDE.md` and
`~/.pi/agent/AGENTS.md`, so both agents reply the same way in every session. Your own text in those
files is never touched; `tack install` refreshes the block. Switch it off with `tack off rules`
(or `tack off rules --pi` for one agent). In pi it also installs `extensions/tack-rules.ts`, which
adds a short reminder before each run, since a local model follows AGENTS.md alone only half the time.

## Quality: the `craft` skill, the judge and the gate

A model left alone builds the first version that runs and says "here you go". Asked to score its
own work, it gives a horse made of boxes 8/10 (self-preference: a model rates its own output higher
than an outside judge does). So the builder never decides when it is done:

- **`craft` skill** (every agent): write the bar first (`QUALITY.md`: the ask, what a top studio
  would ship, 5 to 8 checks, a kill list), pick an approach that can reach it (a real asset first for
  realistic subjects), build, look at the real result, then let the judge decide; fix what the judge
  names until it passes.
- **`tack judge`**: a separate judge (Claude by default; the local model in a fresh context with
  `--local`, or when Claude is missing) gets the bar without the builder's own scores, a reference
  photo of the real subject (`--ref "horse side view"`, from Wikimedia Commons) and the
  screenshots. It describes what it sees, compares with the photo, answers yes/no questions per
  check, scores against fixed anchors (0-2 boxes or a toy ... 8 a studio would ship) and names the
  five fixes that matter most. Exit 0 only when every check is 8 or more. The verdict goes to
  `~/.cache/tack/craft/verdict.json` and is appended to `QUALITY.md`.
- **`craft-gate`** (pi and Claude Code): in pi (`extensions/tack-craft.ts`), a visual build request
  cannot end until a judge verdict newer than the last edit passes; each failed verdict's fixes are
  sent back, up to 6 extra rounds, and the last round must say plainly what is still below the bar.
  Other runs that changed files must run the result and reply with a `Checked:` line. In Claude Code
  it is a Stop hook that fires once, only for build requests. `tack off craft-gate` switches it off.

The commands the skill uses:

```
tack look ./index.html --out shots/round-1 --shots 3 --every 1500 --orbit
tack judge QUALITY.md shots/round-1/*.png --ref "horse side view"
tack asset search "horse rigged" --thumbs shots/assets
tack asset get <uid> --out assets/
tack blender creature --out horse.glb --shots shots/blender
```

`tack look` serves a local file or folder, opens it in headless Chrome (software WebGL; `--gpu` for
the graphics card), saves the screenshots, and prints console errors, failed requests and a `BLANK`
warning for an empty picture. `--orbit` drags the view between shots to see a 3D scene from more
sides. It finds Chrome in the Puppeteer or Playwright cache, on `PATH`, or at `CHROME_PATH`.
`tack asset` searches downloadable Sketchfab models (licence, triangles, animations, thumbnails) and
downloads one as glTF with a `CREDIT.txt`; downloading needs a free Sketchfab API token in
`$SKETCHFAB_API_TOKEN` or `~/.config/tack/sketchfab-token`. `tack blender` runs a Blender script
headless (native or the flatpak); `tack blender creature` builds one smooth organic creature from a
measured parts table (a horse by default), exports GLB and renders three daylight views.

## Uninstall

```
$ tack uninstall
removed 63 skill links, the guard hook and extension, the rules blocks, and ~/.tack
pi, T3 Code, Claude Code and other tools stay installed
```

Ticket records (the `loops` folder) stay: they are the evidence of what agents did; delete
the folder yourself when you no longer need them. Uninstall never undoes tool wiring (such as rtk's hook), since that could strip setup you did
yourself. If tack wired a tool, uninstall names it first; run `tack off <names>` before uninstalling
to unwire them.

## Publish a release

1. Build the binaries into `dist/`: `cargo build --release`, copy `target/release/tack` to
   `dist/tack-macos-arm64`, run `scripts/build-linux.sh`, then write `dist/SHA256SUMS` with
   `shasum -a 256`.
2. Tag and push: `git tag vX.Y.Z && git push origin vX.Y.Z`.
3. Publish: `gh release create vX.Y.Z dist/tack-* dist/SHA256SUMS`. The curl one-liner above
   always installs the latest release.

## Development

- `./verify.sh` runs fmt, clippy, tests and shellcheck. `VERIFY_ONLINE=1 ./verify.sh` also does an
  install / toggle / uninstall smoke run against a temp `HOME`.
- `scripts/build-linux.sh` cross-builds the Linux binaries into `dist/` with rustup's `rust-lld`.
- `scripts/test-linux.sh` runs the tests and an install in a Linux container (podman or docker).

MIT licensed.
