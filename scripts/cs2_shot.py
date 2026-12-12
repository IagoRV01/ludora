"""Take an in-game CS2 screenshot through Ludora's game_console and save it as PNG.
    python scripts/cs2_shot.py <name>        -> frames/cs2/<name>.png
"""
import json, os, pathlib, subprocess, sys, time
ROOT = pathlib.Path(__file__).resolve().parent.parent
EXE = ROOT / "target" / "ludora.exe"
SHOTS = pathlib.Path(os.environ.get("CS2_SHOTS", r"D:/SteamLibrary/steamapps/common/Counter-Strike Global Offensive/game/csgo_addons/puro/screenshots"))
name = sys.argv[1]
before = set(os.listdir(SHOTS)) if SHOTS.exists() else set()
subprocess.run([str(EXE), "game_console", 'commands=["screenshot"]', "wait_ms=800"], capture_output=True)
for _ in range(20):
    time.sleep(0.5)
    new = (set(os.listdir(SHOTS)) if SHOTS.exists() else set()) - before
    if new:
        break
from PIL import Image
f = max(new or os.listdir(SHOTS), key=lambda n: os.path.getmtime(SHOTS / n))
time.sleep(0.5)
out = ROOT / "frames" / "cs2" / f"{name}.png"
out.parent.mkdir(parents=True, exist_ok=True)
Image.open(SHOTS / f).convert("RGB").resize((960, 540)).save(out)
print(out, "(new)" if new else "(OLD - no new screenshot)")
