---
name: craft
description: Make the thing excellent, then prove it by looking at it. Use whenever the user asks you to create, build, make, design or generate something people will see or use (a 3D model or scene, a game, a page, an app, a UI, an animation, an image, an SVG, a tool), and always when they say realistic, AAA, beautiful, polished, pro or "the best". Sets a written quality bar, picks an approach that can reach it (real assets first), builds, looks at the real result with `tack look`, and has an independent judge (`tack judge`, with a reference photo) decide; fixes what the judge names until it passes.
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

## 2. Pick an approach that can reach the bar (10 minutes, not 0)

- How do experts get this result? Find 2 or 3 approaches, then pick the strongest that can run
  here. Never take the first thing that works.
- **Realistic people, animals, vehicles, props: start from a real asset.** Studios scan or sculpt
  them; nobody types them in. `tack asset search "horse rigged" --thumbs shots/assets` lists
  downloadable Sketchfab models with licence, triangles, animations and a thumbnail: open the
  thumbnails, pick the most realistic, `tack asset get <uid> --out assets/`. No token: ask the
  owner once (the message says how), and meanwhile build the best fallback. See `references/sources.md`.
- **Built from code** (no asset fits): one continuous organic surface, never boxes, slabs or
  stuck-together primitives. `tack blender creature --out model.glb --shots shots/blender`
  makes a smooth creature from a measured parts table and renders it from three sides; tune
  its table against a side photo. Details in `references/3d-web.md`.
  This route caps near 5/10 for "realistic": say so if it is all you have.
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

## 5. The judge decides, not you

You cannot grade your own work: builders score their own box horse 8/10. For anything visual run

`tack judge QUALITY.md shots/round-N/*.png --ref "<the real subject, e.g. horse side view>"`

It fetches a reference photo, and a separate judge (Claude, or the local model in a fresh context)
describes what it sees, compares it with the photo, scores each check against fixed anchors and
lists the five fixes that matter most. Exit 0 means every check is 8 or more. Its verdict is
appended to `QUALITY.md`. In pi the gate will not let you stop until a judge verdict newer than
your last edit passes. Never argue with the verdict or soften the bar.

## 6. Fix what the judge named, then go back to 4

Do fix 1 properly, then look and judge again. When the judge says the approach caps the result
(boxes, a low-poly asset, no real hair), change the approach (step 2) instead of polishing it.

## 7. Report

First line: what you made and where. Then the best screenshot's path, and one line:
`Checked: <how you looked> — judge <PASS|FAIL> <check: n/10, ...>`. Name anything below 8, why,
and the one change that would fix it (often: "a real asset; send me a Sketchfab token").
Never call it realistic, finished or AAA unless the judge passed it. Never say "from scratch" for a
downloaded asset.
