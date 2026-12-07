# One smooth organic creature from blended ellipsoids (metaballs), exported as GLB and rendered
# from three sides. Run: tack blender creature --out horse.glb --shots shots/blender
#                         [--parts parts.json] [--color 0.23,0.12,0.06] [--points 0.04,0.03,0.025]
# The body is ONE continuous surface (no boxes, no seams). To make another animal, write a
# parts.json in the same shape as HORSE below, measured from a side photo of the real animal.
#
# parts: list of {"a": [x,y,z], "b": [x,y,z] (optional), "r": [r_along, r_side, r_up] or
#        [start, end] radius pair for a limb chain}. x forward (head), y left, z up, metres.
#        Every part with "mirror": true is copied to -y (legs, ears).
import bpy, json, math, sys
from mathutils import Euler, Vector

argv = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
opt = {argv[i][2:]: argv[i + 1] for i in range(0, len(argv) - 1, 2) if argv[i].startswith("--")}

# A light riding horse, 1.6 m at the withers, measured from side-view conformation photos:
# body length (shoulder point to buttock) = withers height; barrel depth = leg length (~0.8 m);
# head length ~0.6 m; neck as long as the head plus a third.
HORSE = [
    # trunk: barrel, chest, shoulder (slopes forward-down), withers, back, loin, croup, quarters,
    # buttock, belly
    {"a": [0.00, 0, 1.12], "r": [0.62, 0.27, 0.33]},
    {"a": [0.55, 0, 1.15], "r": [0.22, 0.24, 0.32]},
    {"a": [0.42, 0, 1.30], "r": [0.28, 0.20, 0.20], "tilt": 45},
    {"a": [0.36, 0, 1.50], "r": [0.25, 0.12, 0.10]},
    {"a": [-0.10, 0, 1.36], "r": [0.50, 0.22, 0.13]},
    {"a": [-0.62, 0, 1.42], "r": [0.30, 0.23, 0.13], "tilt": -15},
    {"a": [-0.60, 0, 1.12], "r": [0.30, 0.25, 0.32]},
    {"a": [-0.80, 0, 1.22], "r": [0.12, 0.20, 0.22]},
    {"a": [-0.05, 0, 0.90], "r": [0.45, 0.23, 0.10]},
    # neck: deep at the base, flat side to side, crest along the top line
    {"a": [0.60, 0, 1.25], "b": [0.98, 0, 1.80], "r": [0.28, 0.13], "flat": 0.6},
    {"a": [0.45, 0, 1.52], "b": [0.95, 0, 1.88], "r": [0.10, 0.06], "flat": 0.6},
    # head (0.6 m, 58 degrees below level): cranium, cheek and jaw, nasal bone, muzzle, nostrils
    {"a": [1.04, 0, 1.87], "r": [0.12, 0.10, 0.10]},
    {"a": [1.00, 0, 1.73], "r": [0.17, 0.105, 0.16], "tilt": 30},
    {"a": [1.06, 0, 1.86], "b": [1.29, 0, 1.48], "r": [0.11, 0.085], "flat": 0.8},
    {"a": [1.31, 0, 1.44], "r": [0.10, 0.08, 0.095]},
    {"a": [1.37, 0.04, 1.45], "r": [0.035, 0.025, 0.035], "mirror": True},
    # ears
    {"a": [1.00, 0.06, 1.98], "b": [0.99, 0.09, 2.12], "r": [0.04, 0.012], "flat": 0.5, "mirror": True},
    # front legs: forearm, knee, cannon, fetlock, pastern, hoof
    {"a": [0.50, 0.14, 1.00], "b": [0.52, 0.14, 0.52], "r": [0.10, 0.055], "mirror": True},
    {"a": [0.52, 0.14, 0.50], "r": [0.055, 0.05, 0.06], "mirror": True},
    {"a": [0.52, 0.14, 0.48], "b": [0.52, 0.14, 0.18], "r": [0.04, 0.038], "mirror": True},
    {"a": [0.525, 0.14, 0.17], "r": [0.05, 0.045, 0.05], "mirror": True},
    {"a": [0.53, 0.14, 0.15], "b": [0.56, 0.14, 0.07], "r": [0.035, 0.04], "mirror": True},
    {"a": [0.575, 0.14, 0.04], "r": [0.065, 0.055, 0.04], "mirror": True},
    # hind legs: stifle and gaskin, hock, cannon, fetlock, pastern, hoof
    {"a": [-0.50, 0.17, 1.00], "b": [-0.72, 0.16, 0.56], "r": [0.14, 0.06], "mirror": True},
    {"a": [-0.73, 0.16, 0.55], "r": [0.06, 0.045, 0.065], "mirror": True},
    {"a": [-0.72, 0.16, 0.52], "b": [-0.69, 0.16, 0.18], "r": [0.042, 0.038], "mirror": True},
    {"a": [-0.69, 0.16, 0.17], "r": [0.05, 0.045, 0.05], "mirror": True},
    {"a": [-0.68, 0.16, 0.15], "b": [-0.645, 0.16, 0.07], "r": [0.035, 0.04], "mirror": True},
    {"a": [-0.63, 0.16, 0.04], "r": [0.065, 0.055, 0.04], "mirror": True},
    # tail dock and hanging tail
    {"a": [-0.86, 0, 1.42], "b": [-0.98, 0, 1.15], "r": [0.07, 0.045]},
    # mane and tail (dark hair, a separate mesh)
    {"a": [0.40, 0, 1.62], "b": [0.98, 0, 1.98], "r": [0.06, 0.05], "flat": 0.35, "hair": True},
    {"a": [1.02, 0, 1.97], "b": [1.10, 0, 1.92], "r": [0.05, 0.03], "flat": 0.5, "hair": True},
    {"a": [-0.92, 0, 1.36], "b": [-1.00, 0, 0.95], "r": [0.08, 0.10], "flat": 0.55, "hair": True},
    {"a": [-1.00, 0, 0.95], "b": [-1.02, 0, 0.50], "r": [0.10, 0.04], "flat": 0.55, "hair": True},
]

parts = json.load(open(opt["parts"])) if "parts" in opt else HORSE
coat = [float(c) for c in opt.get("color", "0.13,0.055,0.022").split(",")]
points = [float(c) for c in opt.get("points", "0.02,0.015,0.012").split(",")]

bpy.ops.wm.read_factory_settings(use_empty=True)
scene = bpy.context.scene

# Blender's metaball field is s*(1 - d^2/R^2)^3, so the visible surface sits at K*R, not R. Scale
# every size by 1/K so a radius in the table is the radius you see.
THRESHOLD, STIFF = 0.6, 8.0
K = math.sqrt(1 - (THRESHOLD / STIFF) ** (1 / 3))
balls = {}


def ball(kind):
    if kind not in balls:
        mb = bpy.data.metaballs.new(kind)
        mb.resolution, mb.render_resolution, mb.threshold = 0.016, 0.012, THRESHOLD
        ob = bpy.data.objects.new(kind, mb)
        scene.collection.objects.link(ob)
        balls[kind] = ob
    return balls[kind].data


def ellipsoid(mb, c, r, rot=None):
    e = mb.elements.new(type="ELLIPSOID")
    e.co = c
    e.radius = 1.0
    e.size_x, e.size_y, e.size_z = (x / K for x in r)
    e.stiffness = STIFF
    if rot is not None:
        e.rotation = rot


def add(p, side=1):
    mb = ball("hair" if p.get("hair") else "body")
    a = Vector(p["a"]) * Vector((1, side, 1))
    if "b" not in p:
        rot = Euler((0, math.radians(p.get("tilt", 0)), 0)).to_quaternion()
        ellipsoid(mb, a, p["r"], rot)
        return
    b = Vector(p["b"]) * Vector((1, side, 1))
    r0, r1 = p["r"]
    flat = p.get("flat", 1.0)  # side radius as a share of the up radius (necks are flat)
    d = b - a
    n = max(2, int(d.length / (min(r0, r1) * 0.6)) + 1)
    rot = d.to_track_quat("X", "Z")
    for i in range(n):
        t = i / (n - 1)
        r = r0 + (r1 - r0) * t
        ellipsoid(mb, a + d * t, (max(r * 0.9, d.length / n), r * flat, r), rot)


for p in parts:
    add(p)
    if p.get("mirror"):
        add(p, -1)


def material(name, rough, sheen):
    m = bpy.data.materials.new(name)
    m.use_nodes = True
    nt = m.node_tree
    bsdf = nt.nodes["Principled BSDF"]
    bsdf.inputs["Roughness"].default_value = rough
    if "Sheen Weight" in bsdf.inputs:
        bsdf.inputs["Sheen Weight"].default_value = sheen
    col = nt.nodes.new("ShaderNodeVertexColor")
    col.layer_name = "Col"
    nt.links.new(col.outputs["Color"], bsdf.inputs["Base Color"])
    noise = nt.nodes.new("ShaderNodeTexNoise")
    noise.inputs["Scale"].default_value = 90
    bump = nt.nodes.new("ShaderNodeBump")
    bump.inputs["Strength"].default_value = 0.06
    nt.links.new(noise.outputs[0], bump.inputs["Height"])
    nt.links.new(bump.outputs[0], bsdf.inputs["Normal"])
    return m


def smoothstep(e0, e1, x):
    t = min(1.0, max(0.0, (x - e0) / (e1 - e0)))
    return t * t * (3 - 2 * t)


# metaballs -> meshes, smoothed, coloured per vertex (exported to glTF as COLOR_0)
meshes = []
for kind, ob in balls.items():
    bpy.ops.object.select_all(action="DESELECT")
    bpy.context.view_layer.objects.active = ob
    ob.select_set(True)
    bpy.ops.object.convert(target="MESH")
    me_ob = bpy.context.view_layer.objects.active
    me_ob.name = kind
    sm = me_ob.modifiers.new("smooth", "CORRECTIVE_SMOOTH")
    sm.iterations = 6
    bpy.ops.object.modifier_apply(modifier="smooth")
    bpy.ops.object.shade_smooth()
    attr = me_ob.data.color_attributes.new("Col", "FLOAT_COLOR", "POINT")
    head_x = max(v.co.x for v in me_ob.data.vertices)
    for v in me_ob.data.vertices:
        if kind == "hair":
            c = points
        else:
            # dark points: lower legs below the knee, the muzzle, the ear tips
            dark = max(smoothstep(0.58, 0.42, v.co.z), smoothstep(head_x - 0.16, head_x - 0.04, v.co.x), smoothstep(2.02, 2.10, v.co.z))
            c = [coat[i] + (points[i] - coat[i]) * dark for i in range(3)]
        attr.data[v.index].color = (*c, 1)
    me_ob.data.materials.append(material(kind, 0.75 if kind == "hair" else 0.5, 0.2 if kind == "hair" else 0.5))
    meshes.append(me_ob)
mesh = meshes[0]

tris = sum(len(p.vertices) - 2 for m in meshes for p in m.data.polygons)
out = opt.get("out", "creature.glb")
bpy.ops.export_scene.gltf(filepath=out, export_apply=True, use_selection=False)
print(f"creature: {sum(len(m.data.vertices) for m in meshes)} vertices, {tris} triangles -> {out}")

# preview renders: side, three-quarter front, three-quarter rear, in daylight on a ground plane
shots = opt.get("shots")
if shots:
    import os
    os.makedirs(shots, exist_ok=True)
    bpy.ops.mesh.primitive_plane_add(size=40)
    ground = bpy.context.active_object
    gm = bpy.data.materials.new("ground")
    gm.use_nodes = True
    gm.node_tree.nodes["Principled BSDF"].inputs["Base Color"].default_value = (0.18, 0.22, 0.10, 1)
    gm.node_tree.nodes["Principled BSDF"].inputs["Roughness"].default_value = 0.9
    ground.data.materials.append(gm)
    world = bpy.data.worlds.new("sky")
    scene.world = world
    world.use_nodes = True
    sky = world.node_tree.nodes.new("ShaderNodeTexSky")
    world.node_tree.links.new(sky.outputs[0], world.node_tree.nodes["Background"].inputs[0])
    world.node_tree.nodes["Background"].inputs[1].default_value = 0.35
    sun = bpy.data.objects.new("sun", bpy.data.lights.new("sun", "SUN"))
    sun.data.energy = 3.0
    scene.view_settings.exposure = -0.7
    sun.data.angle = math.radians(3)
    sun.rotation_euler = (math.radians(50), 0, math.radians(30))
    scene.collection.objects.link(sun)
    cam = bpy.data.objects.new("cam", bpy.data.cameras.new("cam"))
    cam.data.lens = 50
    scene.collection.objects.link(cam)
    scene.camera = cam
    scene.render.engine = "CYCLES"
    scene.cycles.samples = 48
    scene.cycles.use_denoising = True
    scene.render.resolution_x, scene.render.resolution_y = 1280, 800
    scene.view_settings.view_transform = "AgX" if "AgX" in [v.identifier for v in type(scene.view_settings).bl_rna.properties["view_transform"].enum_items] else "Filmic"
    target = Vector((0.2, 0, 1.0))
    for name, ang in (("side", 90), ("front34", 40), ("rear34", 140)):
        a = math.radians(ang)
        cam.location = target + Vector((math.cos(a) * 6.2, -math.sin(a) * 6.2, 0.3))
        cam.rotation_euler = (target - cam.location).to_track_quat("-Z", "Y").to_euler()
        scene.render.filepath = os.path.join(shots, f"{name}.png")
        bpy.ops.render.render(write_still=True)
        print("shot", scene.render.filepath)
