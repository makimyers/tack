# 3D on the web (Three.js): what "realistic" takes

Vendor three.js locally (one fixed version, e.g. 0.170.0, from jsdelivr) so the page works offline.
Check every `import` inside each addon you copy, and copy what it imports too.

## Light (the biggest win)
- An HDRI from Poly Haven as `scene.environment` (and often `scene.background`, blurred with
  `scene.backgroundBlurriness`), loaded with `RGBELoader` (newer three: `HDRLoader`) through
  `PMREMGenerator`. `RoomEnvironment` is a studio fallback, not outdoor light.
- One sun `DirectionalLight` matching the HDRI's sun direction, `castShadow`, `shadow.mapSize` 2048 to
  4096, a tight shadow camera around the subject, `shadow.bias` about -0.0005 and `normalBias` 0.02.
- `renderer.toneMapping = THREE.AgXToneMapping` (or ACESFilmic), exposure tuned by eye in screenshots.

## Surfaces
- `MeshStandardMaterial` or `MeshPhysicalMaterial` with colour, normal and roughness maps. Fur, coat
  and cloth: `sheen` and `sheenRoughness`. Wet or polished: `clearcoat`.
- Textures: `colorSpace = SRGBColorSpace` on colour maps only; `anisotropy =
  renderer.capabilities.getMaxAnisotropy()`.
- The ground matters as much as the subject: a textured ground (grass, dirt) with normal maps, scale
  right (a 1 m texture tile, not 50 m), fading into fog or the HDRI.

## Shape and motion
- A realistic subject needs a realistic mesh: thousands of triangles, real proportions. Primitives
  (spheres, capsules) read as a toy, whatever the lighting. Stylised assets cap "realistic" near 4/10.
- Skeletal animation through `AnimationMixer`; blend gaits with `crossFadeTo` (0.3 to 0.5 s). Match
  ground or root movement to the gait speed so feet do not slide; feet touch the ground, never float
  or sink (check in a side-on screenshot).
- Idle life: breathing, small head and tail moves, not a frozen pose.

## Camera and finish
- Lens: `fov` 30 to 40 (a 50 mm look), camera at subject height, not straight down. `OrbitControls`
  with damping and limits (no going under the ground).
- Post: `EffectComposer` with `RenderPass`, `GTAOPass` (contact shadow and depth), a faint
  `UnrealBloomPass`, `OutputPass`, then `SMAAPass` or MSAA. Subtle beats loud.
- `renderer.setPixelRatio(Math.min(devicePixelRatio, 2))`, resize handler, no console errors.

## Looking at it
- `tack look http://127.0.0.1:<port>/ --shots 3 --every 1500 --orbit` takes frames over time from
  several sides. Software WebGL is slower: if frames look unfinished, raise `--wait`.
- Read each picture and compare it with a real photo of the subject in your head: proportions,
  material, light, contact with the ground. Score from that.
