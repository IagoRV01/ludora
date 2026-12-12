"""Headless Blender: render a .glb (e.g. a compiled CS2 model exported by Source2Viewer-CLI) and print its skeleton.
Run: tools/blender/blender.exe -b --factory-startup --python scripts/blender_render_glb.py -- <in.glb> <out.png> [azimuth_deg]
"""
import bpy, sys, math, json
from mathutils import Vector

argv = sys.argv[sys.argv.index("--") + 1:]
src, out = argv[0], argv[1]
az = math.radians(float(argv[2]) if len(argv) > 2 else 30)
bpy.ops.wm.read_factory_settings(use_empty=True)
bpy.ops.import_scene.gltf(filepath=src)
arms = [o for o in bpy.data.objects if o.type == "ARMATURE"]
meshes = [o for o in bpy.data.objects if o.type == "MESH"]
info = {"armatures": [(a.name, len(a.data.bones)) for a in arms],
        "meshes": [(m.name, len(m.data.vertices), [mt.name for mt in m.data.materials if mt]) for m in meshes]}
print("GLBINFO " + json.dumps(info))
sc = bpy.context.scene
sc.render.engine = "CYCLES"
sc.cycles.device = "CPU"
sc.cycles.samples = 24
sc.cycles.use_denoising = True
sc.render.threads_mode = "FIXED"
sc.render.threads = 14
sc.render.resolution_x, sc.render.resolution_y = 900, 1100
w = bpy.data.worlds.new("w"); w.use_nodes = True
w.node_tree.nodes["Background"].inputs[0].default_value = (0.55, 0.6, 0.68, 1)
sc.world = w
sun = bpy.data.objects.new("sun", bpy.data.lights.new("sun", "SUN")); sun.data.energy = 3.5
sun.rotation_euler = (math.radians(50), math.radians(10), math.radians(30)); sc.collection.objects.link(sun)
pts = [m.matrix_world @ Vector(c) for m in meshes for c in m.bound_box]
lo = Vector((min(p.x for p in pts), min(p.y for p in pts), min(p.z for p in pts)))
hi = Vector((max(p.x for p in pts), max(p.y for p in pts), max(p.z for p in pts)))
center = (lo + hi) / 2
size = max(hi - lo)
cam = bpy.data.objects.new("cam", bpy.data.cameras.new("cam")); sc.collection.objects.link(cam); sc.camera = cam
cam.data.lens = 60
# glTF is Y-up converted to Blender Z-up; models face +X in Source, -Y after glTF axis conversion is handled by the importer
cam.location = center + Vector((math.cos(az), math.sin(az), 0.25)) * size * 2.4
cam.rotation_euler = (center - cam.location).to_track_quat("-Z", "Y").to_euler()
sc.render.filepath = out
bpy.ops.render.render(write_still=True)
print("RENDERED", out)
