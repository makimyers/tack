---
name: research-first
description: Use when starting a tricky feature, mechanic, art asset, shader, optimization, or architecture task — small or large — where proven expert techniques beat guessing, or when sharpening briefs and GitHub tickets before building.
---

# Research First

**Core principle:** Mine proven expert talks and tutorials before writing code or finalizing specs. Concrete numbers, real techniques, and head-to-head benchmarks beat guessing from memory.

## When to Use (Small and Large Tasks)

| Scope | Trigger | Target sources | Output |
|---|---|---|---|
| **Small task** | One shader, one mechanic, one perf bottleneck, one Blender prop/rig fix | 2–4 targeted videos + local hits | Short **SOURCED** section added directly to the ticket/brief |
| **Large task / Epic** | New system, combat overhaul, LOD pipeline, character/cloth rebuild | 6–12 videos across subtopics | `docs/research/<topic>-YYYY-MM-DD.md` + updated GitHub tickets |

Skip for trivial one-liners, mechanical renames, or topics already answered in the repo's `docs/research/`.

## Workflow

### 1. Audit Current Code & Local Library First
1. Read the current code/ticket and note exact file:line flaws (**SEEN**).
2. Search the local transcript library **before** searching YouTube:
```bash
cd ~/Projects/fork-youtube-transcript-api
.venv/bin/python search_transcripts.py "<1-2 keywords>" -k 8
```
Use **1–2 keywords per query** (multi-word strings silently return 0 rows in SQLite FTS5 when LM Studio embeddings are offline).

### 2. Find & Verify New High-Rated Videos via `yt-dlp`
Never guess YouTube URLs or rely on web snippets alone. Run `yt-dlp` to verify real IDs, view counts, like ratios, and durations, and deduplicate against `transcripts/`:

```bash
python3 - <<'PY'
import glob, subprocess, json
existing = "\n".join(glob.glob("/home/maki/Projects/fork-youtube-transcript-api/transcripts/**/*", recursive=True))
queries = ["ytsearch8:<plain query 1>", "ytsearch8:<plain query 2>"]  # NO boolean OR!
seen, ids = set(), []
for q in queries:
    out = subprocess.check_output(["yt-dlp", "--flat-playlist", "--dump-json", q], text=True, stderr=subprocess.DEVNULL)
    for line in out.strip().splitlines():
        x = json.loads(line)
        vid = x.get("id")
        if vid and vid not in seen and vid not in existing:
            seen.add(vid); ids.append((x.get("view_count") or 0, vid))
for _, vid in sorted(ids, reverse=True)[:12]:
    d = json.loads(subprocess.check_output(["yt-dlp", "--skip-download", "--dump-json", f"https://www.youtube.com/watch?v={vid}"], text=True, stderr=subprocess.DEVNULL))
    v, l = d.get("view_count") or 0, d.get("like_count") or 0
    print(f"{v:>9,} views | {l/v*100 if v else 0:4.1f}% likes | {int(d.get('duration') or 0)//60:02d}m | {d.get('channel')} | {d.get('title')} | {vid}")
PY
```

Prefer primary practitioners (GDC talks, engine core devs, shipped-game postmortems, masterclasses with `>= 3%` like ratio) over generic "10 tips" listicles.

### 3. Curate Shortlist & Wait for Approval
**Do not auto-scrape transcripts unless the owner explicitly asked you to.** Present:
1. A compact table grouped by subtopic: clickable YouTube link, views + like %, duration, and 1 line on what problem it solves.
2. A paste-ready JSON array of the selected video IDs (for the owner or `youtube-transcripts` scraper).

### 4. Mine Transcripts & Upgrade Tickets
Once transcripts are saved, read every file (chunk long talks; never skim just the intro):
- Tag every claim **SEEN** (current code/measurement), **SOURCED** (video ID + quote/number), or **OPEN** (needs a check).
- Extract **concrete mechanisms and numbers** (frame counts, shader UV axes, topology loop rules, bus routing, LOD thresholds) — never vague advice ("make it feel punchy").
- **Bench disagreements:** When experts or docs disagree on cost or feel (e.g., cloth sim methods, renderer paths), add an explicit benchmark step instead of picking by gut.
- For large tasks, write `docs/research/<topic>-YYYY-MM-DD.md` (Current Flaws table → Sourced Technique tables → Ticket Changes).
- Update each affected GitHub issue (`gh issue edit <n>`) or brief with the exact files, specs, numeric acceptance criteria, and verify commands.

## Common Mistakes

| Mistake | Fix |
|---|---|
| Running 5-word queries in `search_transcripts.py` | Split into 1–2 keyword queries so FTS5 matches offline |
| Using `OR` inside `yt-dlp ytsearch8:...` | Run separate plain queries; `OR` silently returns 0 hits |
| Scraping without owner review | Always show the curated table + JSON ID array first |
| Recommending unverified URLs or already-saved videos | Always pull live stats via `yt-dlp` and filter against `transcripts/` |
| Summarizing prose instead of engineering specs | Turn every takeaway into a concrete number, file change, or benchmark |
