"""Headless Blender: retarget the Garry's Mod Puro playermodel (ValveBiped) onto the
Counter-Strike 2 agent skeleton and export a ModelDoc DMX + textures + preview renders.

Run: tools/blender/blender.exe -b --factory-startup --python scripts/blender_puro_to_cs2.py
Inputs : assets/puro/extracted/models/puro.mdl (Workshop 1515159179)
         debug/cs2ref/agents/models/ctm_sas/ctm_sas_thirdperson_body.dmx (decompiled stock agent)
Outputs: <CS2>/content/csgo_addons/puro/models/puro/puro_body.dmx
         <CS2>/content/csgo_addons/puro/models/puro/materials/*.png
         frames/puro/*.png (preview renders)
"""
import bpy, addon_utils, pathlib, math, json, os
from mathutils import Matrix, Vector

ROOT = pathlib.Path(__file__).resolve().parent.parent
CS2 = pathlib.Path(os.environ.get("CS2_DIR", r"D:\SteamLibrary\steamapps\common\Counter-Strike Global Offensive"))
ADDON = CS2 / "content" / "csgo_addons" / "puro"
OUT_MODEL = ADDON / "models" / "puro"
OUT_MAT = OUT_MODEL / "materials"
FRAMES = ROOT / "frames" / "puro"
for d in (OUT_MODEL, OUT_MAT, FRAMES):
    d.mkdir(parents=True, exist_ok=True)

CS2_DMX = ROOT / "debug/cs2ref/agents/models/ctm_sas/ctm_sas_thirdperson_body.dmx"
PURO_MDL = ROOT / "assets/puro/extracted/models/puro.mdl"

# ValveBiped -> CS2 agent skeleton
MAP = {
    "ValveBiped.Bip01_Pelvis": "pelvis",
    "ValveBiped.Bip01_Spine": "spine_0",
    "ValveBiped.Bip01_Spine1": "spine_1",
    "ValveBiped.Bip01_Spine2": "spine_2",
    "ValveBiped.Bip01_Spine4": "spine_3",
    "ValveBiped.Bip01_Neck1": "neck_0",
    "ValveBiped.Bip01_Head1": "head_0",
}
for s in "LR":
    MAP.update({
        f"ValveBiped.Bip01_{s}_Clavicle": f"clavicle_{s}",
        f"ValveBiped.Bip01_{s}_UpperArm": f"arm_upper_{s}",
        f"ValveBiped.Bip01_{s}_Forearm": f"arm_lower_{s}",
        f"ValveBiped.Bip01_{s}_Hand": f"hand_{s}",
        f"ValveBiped.Bip01_{s}_Thigh": f"leg_upper_{s}",
        f"ValveBiped.Bip01_{s}_Calf": f"leg_lower_{s}",
        f"ValveBiped.Bip01_{s}_Foot": f"ankle_{s}",
        f"ValveBiped.Bip01_{s}_Toe0": f"ball_{s}",
    })
    for vb, cs in (("0", "thumb"), ("1", "index"), ("2", "middle"), ("3", "ring"), ("4", "pinky")):
        MAP[f"ValveBiped.Bip01_{s}_Finger{vb}"] = f"finger_{cs}_{'0' if cs != 'thumb' else '0'}_{s}"
        MAP[f"ValveBiped.Bip01_{s}_Finger{vb}1"] = f"finger_{cs}_1_{s}"
        MAP[f"ValveBiped.Bip01_{s}_Finger{vb}2"] = f"finger_{cs}_2_{s}"

# where each mapped bone should point (next joint in the chain)
TIP = {"ValveBiped.Bip01_Pelvis": "ValveBiped.Bip01_Spine", "ValveBiped.Bip01_Spine": "ValveBiped.Bip01_Spine1",
       "ValveBiped.Bip01_Spine1": "ValveBiped.Bip01_Spine2", "ValveBiped.Bip01_Spine2": "ValveBiped.Bip01_Spine4",
       "ValveBiped.Bip01_Spine4": "ValveBiped.Bip01_Neck1", "ValveBiped.Bip01_Neck1": "ValveBiped.Bip01_Head1"}
for s in "LR":
    p = f"ValveBiped.Bip01_{s}_"
    TIP.update({p + "Clavicle": p + "UpperArm", p + "UpperArm": p + "Forearm", p + "Forearm": p + "Hand",
                p + "Hand": p + "Finger2", p + "Thigh": p + "Calf", p + "Calf": p + "Foot"})
    for f in "01234":
        TIP[p + f"Finger{f}"] = p + f"Finger{f}1"
        TIP[p + f"Finger{f}1"] = p + f"Finger{f}2"

# unmapped Puro bones whose weights go to a CS2 bone
MERGE = {"tail": "pelvis", "_ear_": "head_0", "forward": "head_0", "Anim_Attachment_RH": "hand_R", "Anim_Attachment_LH": "hand_L"}


def log(*a):
    print("[puro]", *a, flush=True)


def enable_addons():
    addon_utils.enable("SourceIO", default_set=True)
    addon_utils.enable("io_scene_valvesource", default_set=True)


bpy.ops.wm.read_factory_settings(use_empty=True)
enable_addons()

# ---------------------------------------------------------------- import
before = set(bpy.data.objects)
bpy.ops.import_scene.smd(filepath=str(CS2_DMX))
cs2_objs = set(bpy.data.objects) - before
cs2_arm = next(o for o in cs2_objs if o.type == "ARMATURE")
cs2_arm_name = cs2_arm.name

before = set(bpy.data.objects)
bpy.ops.sourceio.mdl(directory=str(PURO_MDL.parent) + "\\", files=[{"name": PURO_MDL.name}], discover_resources=True,
                     import_textures=True, import_physics=False, import_animations=False, scale=1.0)
puro_objs = set(bpy.data.objects) - before
puro_arm = next(o for o in puro_objs if o.type == "ARMATURE")
puro_meshes = [o for o in puro_objs if o.type == "MESH"]
log("cs2 bones", len(cs2_arm.data.bones), "puro bones", len(puro_arm.data.bones), "meshes", [m.name for m in puro_meshes])

cs2_head = {b.name: cs2_arm.matrix_world @ b.head_local for b in cs2_arm.data.bones}


def select_only(objs, active=None):
    bpy.ops.object.select_all(action="DESELECT")
    for o in objs:
        o.select_set(True)
    bpy.context.view_layer.objects.active = active or objs[0]


# ---------------------------------------------------------------- orient + scale Puro
for m in puro_meshes:
    if m.data.shape_keys:
        select_only([m])
        bpy.ops.object.shape_key_remove(all=True)
for o in puro_objs:
    if o.parent is None:
        o.rotation_euler.z += math.radians(90)  # GMod models face -Y, CS2 agents face +X
bpy.context.view_layer.update()
pelvis_z = (puro_arm.matrix_world @ puro_arm.data.bones["ValveBiped.Bip01_Pelvis"].head_local).z
scale = cs2_head["pelvis"].z / pelvis_z
for o in puro_objs:
    if o.parent is None:
        o.scale *= scale
bpy.context.view_layer.update()
select_only([puro_arm] + puro_meshes, puro_arm)
bpy.ops.object.transform_apply(location=False, rotation=True, scale=True)
log("scale factor", round(scale, 3))

# ---------------------------------------------------------------- fit the pose to the CS2 skeleton
select_only([puro_arm])
bpy.ops.object.mode_set(mode="EDIT")
for eb in puro_arm.data.edit_bones:
    eb.inherit_scale = "NONE"
bpy.ops.object.mode_set(mode="POSE")


def depth(b):
    d = 0
    while b.parent:
        d += 1
        b = b.parent
    return d


W = puro_arm.matrix_world
Winv = W.inverted()
for pb in sorted(puro_arm.pose.bones, key=lambda p: depth(p.bone)):
    if pb.name not in MAP or MAP[pb.name] not in cs2_head:
        continue
    cur = W @ pb.matrix
    rot = cur.to_quaternion()
    head_t = cs2_head[MAP[pb.name]]
    stretch = 1.0
    tip = TIP.get(pb.name)
    if tip and tip in MAP and MAP[tip] in cs2_head and tip in puro_arm.pose.bones:
        want = cs2_head[MAP[tip]] - head_t
        cur_tip = W @ puro_arm.pose.bones[tip].matrix.translation
        have_dir = cur_tip - cur.translation
        if have_dir.length > 1e-6 and want.length > 1e-6:
            rot = have_dir.rotation_difference(want) @ rot
            # stretch along the bone's own Y axis so the child joint lands on its target
            ylen = (cur_tip - cur.translation).length
            stretch = want.length / ylen if ylen > 1e-6 else 1.0
    m = Matrix.Translation(head_t) @ rot.to_matrix().to_4x4() @ Matrix.Diagonal((1.0, 1.0, 1.0, 1.0))
    pb.matrix = Winv @ m
    bpy.context.view_layer.update()
    if abs(stretch - 1.0) > 1e-3:
        # local Y stretch (bone axis); children ignore scale (inherit_scale NONE)
        # project the wanted axis onto the bone Y to get the right scale component
        pb.scale = Vector((1.0, max(0.2, min(5.0, stretch)), 1.0)) if False else pb.scale
bpy.ops.object.mode_set(mode="OBJECT")

# report fit error
err = []
for pn, cn in MAP.items():
    if pn in puro_arm.pose.bones and cn in cs2_head:
        err.append(((W @ puro_arm.pose.bones[pn].matrix.translation) - cs2_head[cn]).length)
log("fit: bones", len(err), "max err", round(max(err), 3), "mean", round(sum(err) / len(err), 3))

# ---------------------------------------------------------------- bake + reskin
for m in puro_meshes:
    select_only([m])
    for mod in list(m.modifiers):
        if mod.type == "ARMATURE":
            bpy.ops.object.modifier_apply(modifier=mod.name)
    m.parent = None
select_only(puro_meshes, puro_meshes[0])
bpy.ops.object.join()
body = bpy.context.view_layer.objects.active
body.name = "puro_body"
body.data.name = "puro_body"
bpy.ops.object.transform_apply(location=True, rotation=True, scale=True)

renamed = merged = 0
for vg in list(body.vertex_groups):
    if vg.name in MAP:
        target = MAP[vg.name]
        if target in body.vertex_groups:
            continue
        vg.name = target
        renamed += 1
vidx = {}
for vg in list(body.vertex_groups):
    if vg.name in cs2_head:
        continue
    target = next((t for k, t in MERGE.items() if k in vg.name), None)
    if target is None:
        # unmapped ValveBiped bone: fall back to its nearest mapped ancestor
        b = puro_arm.data.bones.get(vg.name)
        while b and b.name not in MAP:
            b = b.parent
        target = MAP[b.name] if b else "pelvis"
    tg = body.vertex_groups.get(target) or body.vertex_groups.new(name=target)
    for v in body.data.vertices:
        for g in v.groups:
            if g.group == vg.index and g.weight > 0:
                tg.add([v.index], g.weight, "ADD")
    body.vertex_groups.remove(vg)
    merged += 1
log("vertex groups renamed", renamed, "merged", merged, "final", sorted(g.name for g in body.vertex_groups))

body.parent = cs2_arm
mod = body.modifiers.new("Armature", "ARMATURE")
mod.object = cs2_arm

# remove everything that is not the CS2 armature or the new body; keep both in the scene root
for o in list(bpy.data.objects):
    if o not in (cs2_arm, body):
        bpy.data.objects.remove(o, do_unlink=True)
root_col = bpy.context.scene.collection
for o in (cs2_arm, body):
    for c in list(o.users_collection):
        c.objects.unlink(o)
    root_col.objects.link(o)
for c in list(bpy.data.collections):
    bpy.data.collections.remove(c)

# ---------------------------------------------------------------- material + textures
mat = body.data.materials[0]
mat.name = "models/puro/materials/puro_body.vmat"
for i in range(1, len(body.data.materials)):
    body.data.materials[i] = mat
saved = {}
for img in bpy.data.images:
    if img.name in ("Body", "Body_N", "Body_Happy", "Body_Happy_N", "Body_Cry", "Body_Cry_N") and img.size[0] > 0:
        out = OUT_MAT / f"puro_{img.name.lower()}.png"
        img.filepath_raw = str(out)
        img.file_format = "PNG"
        img.save()
        saved[img.name] = str(out)
log("textures", saved)

# ---------------------------------------------------------------- export DMX for ModelDoc
sc = bpy.context.scene
sc.vs.export_path = str(OUT_MODEL) + "\\"
sc.vs.export_format = "DMX"
sc.vs.dmx_encoding = "9"
sc.vs.dmx_format = "22_modeldoc"
sc.vs.up_axis = "Z"
sc.vs.material_path = ""  # the CS2 DMX import left the SAS material folder here
select_only([body])
for old in OUT_MODEL.glob("*.dmx"):
    old.unlink()
bpy.ops.export_scene.smd(export_scene=True)
log("exported", sorted(p.name for p in OUT_MODEL.glob("*.dmx")))
sc = bpy.context.scene
cs2_arm = bpy.data.objects[cs2_arm_name]
body = bpy.data.objects["puro_body"]
bpy.ops.wm.save_as_mainfile(filepath=str(ROOT / "debug" / "puro_cs2.blend"))

# ---------------------------------------------------------------- preview renders (Cycles CPU, 14 threads)
sc.render.engine = "CYCLES"
sc.cycles.device = "CPU"
sc.cycles.samples = 24
sc.cycles.use_denoising = True
sc.render.threads_mode = "FIXED"
sc.render.threads = 14
sc.render.resolution_x, sc.render.resolution_y = 900, 1100
world = bpy.data.worlds.new("w")
world.use_nodes = True
world.node_tree.nodes["Background"].inputs[0].default_value = (0.55, 0.6, 0.68, 1)
world.node_tree.nodes["Background"].inputs[1].default_value = 1.2
sc.world = world
sun = bpy.data.objects.new("sun", bpy.data.lights.new("sun", "SUN"))
sun.data.energy = 3.5
sun.rotation_euler = (math.radians(50), math.radians(10), math.radians(30))
sc.collection.objects.link(sun)
cam = bpy.data.objects.new("cam", bpy.data.cameras.new("cam"))
sc.collection.objects.link(cam)
sc.camera = cam
cam.data.lens = 60
height = max((body.matrix_world @ Vector(c)).z for c in body.bound_box)


def shoot(name, az_deg, pose=None):
    if pose:
        bpy.context.view_layer.objects.active = cs2_arm
        bpy.ops.object.mode_set(mode="POSE")
        for bn, (ax, ang) in pose.items():
            pb = cs2_arm.pose.bones[bn]
            pb.rotation_mode = "XYZ"
            setattr(pb.rotation_euler, ax, math.radians(ang))
        bpy.ops.object.mode_set(mode="OBJECT")
    az = math.radians(az_deg)
    dist = height * 2.4
    cam.location = (math.cos(az) * dist, math.sin(az) * dist, height * 0.55)
    direction = Vector((0, 0, height * 0.5)) - cam.location
    cam.rotation_euler = direction.to_track_quat("-Z", "Y").to_euler()
    sc.render.filepath = str(FRAMES / f"{name}.png")
    bpy.ops.render.render(write_still=True)
    log("render", sc.render.filepath)


shoot("puro_cs2_front", 0)
shoot("puro_cs2_side", 90)
shoot("puro_cs2_threequarter", 35)
# deformation test: bend arms/legs/head on the CS2 skeleton
shoot("puro_cs2_posed", 30, {"arm_upper_L": ("x", -40), "arm_lower_L": ("z", 50), "arm_upper_R": ("x", 40),
                             "leg_upper_L": ("z", 30), "leg_lower_L": ("z", -45), "head_0": ("y", 20)})
print("[puro] DONE " + json.dumps({"scale": scale, "renamed": renamed, "merged": merged}))
