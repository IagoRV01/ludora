"""Run a Ludora command and save a terminal-style screenshot of it (PNG + the raw JSON).

    python scripts/ludora_capture.py <name> [--title "..."] [--lines 42] [--pick "key,key2"] -- <ludora args...>

Output goes to frames/ludora/<name>.png and .json. Personal data is redacted before
rendering (Steam ids, persona name, the Windows user name), so the images are safe
to publish in docs/examples.
"""
import argparse, json, pathlib, re, subprocess, sys
from PIL import Image, ImageDraw, ImageFont

ROOT = pathlib.Path(__file__).resolve().parent.parent
EXE = ROOT / "target" / "ludora.exe"
OUT = ROOT / "frames" / "ludora"

BG, FG, DIM = (22, 24, 31), (220, 223, 228), (120, 126, 140)
KEY, STR, NUM, LIT, PROMPT = (126, 178, 255), (152, 214, 133), (240, 168, 104), (214, 140, 230), (255, 204, 102)


def redact(text: str) -> str:
    text = re.sub(r"7656119\d{10}", "7656119XXXXXXXXXX", text)
    text = re.sub(r'("account_id":\s*)\d+', r"\g<1>123456789", text)
    text = re.sub(r'("persona_name":\s*)"[^"]*"', r'\g<1>"<your name>"', text)
    text = re.sub(r"(?i)users\\\\[^\\\"]+", r"Users\\\\<user>", text)
    text = re.sub(r"(?i)users/[^/\"]+", "Users/<user>", text)
    text = re.sub(r"(?i)userdata\\\\\d+", r"userdata\\\\<account>", text)
    return text


def pick(data, keys):
    if not keys or not isinstance(data, dict):
        return data
    out = {}
    for k in keys:
        cur = data
        for part in k.split("."):
            cur = cur.get(part) if isinstance(cur, dict) else None
        out[k] = cur
    return out


def colorize(line):
    """Yield (text, color) spans for one JSON line."""
    pos = 0
    for m in re.finditer(r'("(?:[^"\\]|\\.)*")(\s*:)?|(-?\d+(?:\.\d+)?)|\b(true|false|null)\b', line):
        if m.start() > pos:
            yield line[pos:m.start()], FG
        if m.group(1):
            yield m.group(1), KEY if m.group(2) else STR
            if m.group(2):
                yield m.group(2), FG
        elif m.group(3):
            yield m.group(3), NUM
        else:
            yield m.group(4), LIT
        pos = m.end()
    if pos < len(line):
        yield line[pos:], FG


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("name")
    ap.add_argument("--title", default="")
    ap.add_argument("--lines", type=int, default=42)
    ap.add_argument("--width", type=int, default=118)
    ap.add_argument("--pick", default="", help="comma list of (dotted) keys to keep from the JSON")
    argv = sys.argv[1:]
    cut = argv.index("--") if "--" in argv else len(argv)
    a = ap.parse_args(argv[:cut])
    args = argv[cut + 1:]
    r = subprocess.run([str(EXE), *args], capture_output=True, text=True, encoding="utf-8", timeout=180)
    raw = r.stdout
    try:
        data = pick(json.loads(raw), [k for k in a.pick.split(",") if k])
        body = json.dumps(data, indent=2, ensure_ascii=False)
    except json.JSONDecodeError:
        body = raw
    body = redact(body)
    OUT.mkdir(parents=True, exist_ok=True)
    (OUT / f"{a.name}.json").write_text(redact(raw), encoding="utf-8")

    lines = []
    for l in body.splitlines():
        while len(l) > a.width:
            lines.append(l[: a.width])
            l = "    " + l[a.width:]
        lines.append(l)
    extra = len(lines) - a.lines
    if extra > 0:
        lines = lines[: a.lines] + [f"… {extra} more lines (full output in {a.name}.json)"]

    font = ImageFont.truetype("C:/Windows/Fonts/CascadiaMono.ttf", 15)
    bold = ImageFont.truetype("C:/Windows/Fonts/consolab.ttf", 15)
    cw = font.getbbox("M")[2]
    lh = 20
    pad = 22
    head = 38
    cmd = redact("ludora " + " ".join(f'"{x}"' if " " in x else x for x in args))
    width = pad * 2 + cw * (a.width + 2)
    height = head + pad + lh * (len(lines) + 2 + (1 if a.title else 0)) + pad
    img = Image.new("RGB", (width, height), BG)
    d = ImageDraw.Draw(img)
    d.rectangle([0, 0, width, head - 8], fill=(34, 37, 46))
    for i, c in enumerate([(255, 95, 86), (255, 189, 46), (39, 201, 63)]):
        d.ellipse([14 + i * 22, 10, 28 + i * 22, 24], fill=c)
    d.text((90, 9), "Ludora · PowerShell" + (f"  —  {a.title}" if a.title else ""), font=font, fill=DIM)
    y = head + 6
    d.text((pad, y), "PS> ", font=bold, fill=PROMPT)
    d.text((pad + cw * 4, y), cmd[: a.width - 4], font=bold, fill=FG)
    y += lh * 2
    for l in lines:
        x = pad
        if l.startswith("… "):
            d.text((x, y), l, font=font, fill=DIM)
        else:
            for text, col in colorize(l):
                d.text((x, y), text, font=font, fill=col)
                x += cw * len(text)
        y += lh
    img.save(OUT / f"{a.name}.png", optimize=True)
    print(OUT / f"{a.name}.png")


if __name__ == "__main__":
    sys.exit(main())
