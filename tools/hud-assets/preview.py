#!/usr/bin/env python3
"""Pictures of the in-game HUD without the game.

Runs the plugin's own tests, which draw the HUD through a stand-in ViceHook,
and paints what they drew with the real pictures and typeface. The overlay in
the game draws the same list, but its text rendering is Windows' own.

Needs: pip install playwright fonttools, g++, and VICEHOOK_SDK set.
Run:   python3 tools/hud-assets/preview.py OUT_FOLDER [1920x1080]
"""
import html
import os
import pathlib
import subprocess
import sys
import tempfile

from fontTools.ttLib import TTFont
from playwright.sync_api import sync_playwright

ROOT = pathlib.Path(__file__).resolve().parents[2]
ASSETS = ROOT / "src-tauri" / "hud-assets"
out = pathlib.Path(sys.argv[1])
size = sys.argv[2] if len(sys.argv) > 2 else "1920x1080"
W, H = map(int, size.split("x"))
out.mkdir(parents=True, exist_ok=True)

with tempfile.TemporaryDirectory() as tmp:
    widths = pathlib.Path(tmp) / "widths"
    with widths.open("w") as f:
        for face, name in ((0, "medium"), (1, "medium"), (2, "bold")):
            font = TTFont(ASSETS / f"font-{name}.ttf")
            cmap, hmtx, em = font.getBestCmap(), font["hmtx"], font["head"].unitsPerEm
            for code in range(32, 256):
                if code in cmap:
                    f.write(f"{face} {code} {hmtx[cmap[code]][0] / em}\n")
    subprocess.run([ROOT / "vicehook-plugin/test/run.sh"], check=True, stdout=subprocess.DEVNULL,
                   env={**os.environ, "HUD_DUMP": tmp, "HUD_WIDTHS": str(widths), "HUD_SIZE": size})
    with sync_playwright() as p:
        browser = p.chromium.launch()
        page = browser.new_page(viewport={"width": W, "height": H})
        for frame in sorted(pathlib.Path(tmp).glob("*.txt")):
            body = []
            for line in frame.read_text().splitlines():
                kind, x, y, w, h, color, align, opacity, font, part, text = line.split("\t")
                x, y, w, h = float(x) * W, float(y) * H, float(w) * W, float(h) * H
                if kind == "r":
                    body.append(f'<div style="left:{x}px;top:{y}px;width:{w}px;height:{h}px;background:#{color}"></div>')
                elif kind == "t":
                    shift = {"0": "0", "1": "-50%", "2": "-100%"}[align]
                    weight = "b" if font == "2" else "m"
                    body.append(f'<div style="left:{x}px;top:{y}px;font:{h}px/1.366 {weight};color:#{color};white-space:pre;transform:translateX({shift})">{html.escape(text)}</div>')
                else:
                    name = text.replace("\\", "/").split("/")[-1]
                    src = (ASSETS / name).as_uri()
                    sx, sy, sw, sh = map(float, part.split(","))
                    if sw:
                        k = w / sw
                        body.append(f'<div style="left:{x}px;top:{y}px;width:{w}px;height:{h}px;overflow:hidden;opacity:{opacity}"><img src="{src}" style="left:{-sx * k}px;top:{-sy * k}px;width:{2453 * k}px"></div>')
                    else:
                        body.append(f'<img src="{src}" style="left:{x}px;top:{y}px;width:{w}px;height:{h}px;opacity:{opacity}">')
            doc = pathlib.Path(tmp) / "page.html"
            doc.write_text(f'''<meta charset="utf-8"><style>
                @font-face{{font-family:m;src:url({(ASSETS / "font-medium.ttf").as_uri()})}}
                @font-face{{font-family:b;src:url({(ASSETS / "font-bold.ttf").as_uri()})}}
                body{{margin:0;height:100vh;background:linear-gradient(#2a3f5c,#8f7f86 60%,#3f4438 61%,#23261f)}}
                div,img{{position:absolute}}</style>{"".join(body)}''')
            page.goto(doc.as_uri())
            page.wait_for_function("document.fonts.status === 'loaded'")
            page.screenshot(path=str(out / f"{frame.stem}.png"))
        browser.close()
print(f"{len(list(out.glob('*.png')))} pictures in {out}")
