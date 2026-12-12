"""Headless Blender: import the CS2 agent body (DMX) and the Puro MDL, print both skeletons.
Run: tools/blender/blender.exe -b --factory-startup --python scripts/blender_inspect_rigs.py
"""
import bpy, addon_utils, pathlib, json

ROOT = pathlib.Path(__file__).resolve().parent.parent
addon_utils.enable("SourceIO", default_set=True)
addon_utils.enable("io_scene_valvesource", default_set=True)
bpy.ops.wm.read_factory_settings(use_empty=True)
addon_utils.enable("SourceIO", default_set=True)
addon_utils.enable("io_scene_valvesource", default_set=True)

cs2 = ROOT / "debug/cs2ref/agents/models/ctm_sas/ctm_sas_thirdperson_body.dmx"
puro = ROOT / "assets/puro/extracted/models/puro.mdl"

before = set(bpy.data.objects)
bpy.ops.import_scene.smd(filepath=str(cs2))
cs2_objs = set(bpy.data.objects) - before
before = set(bpy.data.objects)
bpy.ops.sourceio.mdl(directory=str(puro.parent) + "\\", files=[{"name": puro.name}], discover_resources=True, import_textures=True, import_physics=False, import_animations=False)
puro_objs = set(bpy.data.objects) - before

def dump(objs, tag):
    out = {"objects": [(o.name, o.type, [round(x, 2) for x in o.dimensions]) for o in objs]}
    for o in objs:
        if o.type == "ARMATURE":
            out["armature"] = o.name
            out["matrix_world_scale"] = [round(x, 4) for x in o.matrix_world.to_scale()]
            out["bones"] = [(b.name, b.parent.name if b.parent else None, [round(v, 2) for v in (o.matrix_world @ b.head_local)]) for b in o.data.bones]
        if o.type == "MESH":
            out.setdefault("meshes", []).append({"name": o.name, "verts": len(o.data.vertices), "groups": len(o.vertex_groups),
                "materials": [m.name for m in o.data.materials if m], "uv": [u.name for u in o.data.uv_layers]})
    print(f"==={tag}===" + json.dumps(out))

dump(cs2_objs, "CS2")
dump(puro_objs, "PURO")
print("IMAGES", [(i.name, i.size[:], i.filepath) for i in bpy.data.images])
