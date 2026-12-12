"""Build the CS2 ModelDoc files for the Puro addon from the decompiled stock SAS agent.

    python scripts/make_puro_vmdl.py

Reads  debug/cs2ref/agents/models/ctm_sas/ctm_sas.vmdl (+ its first-person/defuse DMX)
Writes <CS2>/content/csgo_addons/puro/models/puro/puro.vmdl, ref/*.dmx and materials/puro_body.vmat
"""
import os, pathlib, re, shutil
from PIL import Image

ROOT = pathlib.Path(__file__).resolve().parent.parent
CS2 = pathlib.Path(os.environ.get("CS2_DIR", r"D:\SteamLibrary\steamapps\common\Counter-Strike Global Offensive"))
REF = ROOT / "debug/cs2ref/agents/models/ctm_sas"
OUT = CS2 / "content/csgo_addons/puro/models/puro"
(OUT / "ref").mkdir(parents=True, exist_ok=True)
(OUT / "materials").mkdir(parents=True, exist_ok=True)

lines = (REF / "ctm_sas.vmdl").read_text(encoding="utf-8").splitlines()


def block(cls, start=0):
    """(first, last) line indexes of the KV3 block whose _class is `cls`."""
    for i in range(start, len(lines)):
        if lines[i].strip() == f'_class = "{cls}"':
            j = i
            while lines[j].strip() != "{":
                j -= 1
            depth, k = 0, j
            while True:
                depth += lines[k].count("{") + lines[k].count("[") - lines[k].count("}") - lines[k].count("]")
                if depth == 0 and k > j:
                    return j, k
                k += 1
    return None


def drop(cls):
    n = 0
    while (b := block(cls)) is not None:
        del lines[b[0]:b[1] + 1]
        n += 1
    return n


removed = {c: drop(c) for c in ["AnimationList", "MorphControlList", "MorphRuleList", "AnimConstraintDotToMorph"]}

text = "\n".join(lines)
# render meshes: Puro body, stock first-person arms / sleeves / defuse kit (copied next to the model)
text = text.replace('"agents/models/ctm_sas/ctm_sas_thirdperson_body.dmx"', '"models/puro/puro_body.dmx"')
for src in ["ctm_sas_firstperson_default_gloves_arms2.dmx", "ctm_sas_firstperson_sleeves3.dmx", "ctm_sas_defusekit4.dmx"]:
    shutil.copy2(REF / src, OUT / "ref" / src)
    text = text.replace(f'"agents/models/ctm_sas/{src}"', f'"models/puro/ref/{src}"')
# no gloves on Puro's paws
text = re.sub(r'\s*\{\s*_class = "RenderMeshFile"\s*name = "thirdperson_default_gloves"\s*filename = "[^"]*"\s*\},', "", text)
text = text.replace('"thirdperson_default_gloves",', "")
assert "agents/models/ctm_sas" not in text, re.findall(r'"agents/models/ctm_sas[^"]*"', text)
(OUT / "puro.vmdl").write_text(text + "\n", encoding="utf-8")

# glossy black latex: low roughness, no metal
Image.new("L", (64, 64), 70).save(OUT / "materials/puro_body_rough.png")
vmat = '''// Puro (Changed) body - csgo_character shader, like the stock agents
"Layer0"
{
	"shader"	"csgo_character.vfx"
	"F_SUPPORTS_DECALS"	"1"
	"g_flAmbientOcclusionMasking"	"0.99"
	"g_flModelTintAmount"	"1.0"
	"g_vColorTint"	"[1.0 1.0 1.0 0.0]"
	"TextureColor"	"models/puro/materials/puro_body.png"
	"TextureNormal"	"models/puro/materials/puro_body_n.png"
	"TextureRoughness"	"models/puro/materials/puro_body_rough.png"
	"TextureBloodMask"	"materials/default/default_mask.tga"
}
'''
(OUT / "materials/puro_body.vmat").write_text(vmat, encoding="utf-8")
print("removed blocks:", removed)
print("wrote", OUT / "puro.vmdl", "and puro_body.vmat")
