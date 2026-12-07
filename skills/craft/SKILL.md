---
name: craft
description: Make the thing excellent, then prove it by looking at it. Use whenever the user asks you to create, build, make, design or generate something people will see or use (a 3D model or scene, a game, a page, an app, a UI, an animation, an image, an SVG, a tool), and always when they say realistic, AAA, beautiful, polished, pro or "the best". Sets a written quality bar, researches how experts do it, builds, looks at the real result with `tack look`, scores it harshly, fixes the worst flaw, and repeats until it passes.
---

# Craft: build it like a senior artist-engineer, then prove it

The owner asks for the real thing, not a sketch. A first version that runs is round 1 of 5, never the
answer. Short replies, never short work: put the effort into the result, not into the message.

## 1. Write the bar first (`QUALITY.md` in the project)

- The ask, word for word.
- **The reference:** what a top studio or expert would ship for this ask, in concrete terms.
  "Realistic 3D horse" means correct anatomy and proportions, a dense mesh with PBR coat textures,
  mane and tail hair, a skeletal rig with walk, trot, canter and gallop that plant the hooves, soft
  shadows and image-based light. A flat-coloured low-poly model is not realistic, however well lit.
- **5 to 8 checks**, each one you can pass or fail by looking at a picture or running a command.
- **Kill list:** what would make an expert laugh (blank canvas, floating feet, placeholder boxes,
  default grey material, a console error, text overflow, an unasked-for stylised look).

## 2. Research before you build (10 minutes, not 0)

- How do experts get this result? Find 2 or 3 approaches, then pick the strongest that can run
  here. Never take the first thing that works.
- Best assets first, and say where each came from and its licence. See `references/sources.md`.
- Medium-specific bars and techniques: `references/3d-web.md` for Three.js, WebGL and 3D scenes.
  Godot work: the godot skills (3d-essentials, rendering-pipeline, shader-basics).

## 3. Build round 1

Whole thing, end to end, so you can look at it. Serve web pages on a free port, never 8080
(the local model uses it).

## 4. Look at the real result

- Pages, scenes, games, SVG: `tack look <url-or-file> --out shots/round-1 --shots 3 --every 1500`.
  It prints the screenshot paths, console errors, failed requests and a `BLANK` warning if the
  picture is empty. Then **open every screenshot with your read tool and actually look.**
  Add `--orbit` for a 3D scene with OrbitControls to see more sides.
- Tools, scripts, apps: run them on real input and read the output; run the tests.
- A console error, a failed request or a `BLANK` warning fails the round on the spot.

## 5. Score like a harsh art director

In `QUALITY.md` under `## Round N`: each check scored 0 to 10 against the reference (not against
round 1), one line of evidence each, then the single biggest flaw. 8 means a professional would
accept it. Be honest: a score you cannot back with what you saw in the picture is a 3 at most.

## 6. Fix the biggest flaw, then go back to 4

Stop when every check is 8 or more, or after 5 rounds. If an approach caps below 8 (the only asset is
low-poly, no GPU feature), switch approach instead of polishing it, or say plainly what blocks it.

## 7. Second opinion (big or visual work)

`tack review QUALITY.md shots/round-N/*.png` sends the bar and the screenshots to Claude, which
scores them and lists the top fixes. Do those fixes, look again, update the scores.

## 8. Report

First line: what you made and where. Then the best screenshot's path, and one line:
`Checked: <how you looked> — scores <check: n/10, ...>`. Name anything below 8 and why.
Never call it realistic, finished or AAA while a check is below 8. Never say "from scratch" for a
downloaded asset.
