#!/usr/bin/env python3
"""Draws the in-game HUD's pictures into src-tauri/hud-assets.

ViceHook only draws flat rectangles, text and pictures, so every rounded
shape, icon and fade in the HUD is a PNG drawn here. Sizes are in the HUD's
own 1600x900 units and drawn at twice that, which stays sharp at 4K.

Needs: pip install playwright fonttools brotli
Run:   python3 tools/hud-assets/make.py
"""
import base64
import pathlib

from fontTools.ttLib import TTFont
from fontTools.varLib import instancer
from playwright.sync_api import sync_playwright

ROOT = pathlib.Path(__file__).resolve().parents[2]
OUT = ROOT / "src-tauri" / "hud-assets"
TEAL, AMBER, DIM, INK, WHITE = "#4fe8d3", "#ffc65c", "#b9b1c7", "#0e091a", "#ffffff"

ICONS = {
    "walk": "M13 3.5a1.5 1.5 0 1 0 .01 0M9.5 21l2.5-6-2.5-3 1.5-4.5 3 1 1.8 2.8 2.7.9M12 15l3 2 1 4M10.5 8 7.5 9.5 6.5 13",
    "drive": "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18M12 10a2 2 0 1 0 0 4 2 2 0 0 0 0-4M3.4 10 10 11.7M20.6 10 14 11.7M12 14v7",
    "fly": "M5 15a2 2 0 1 0 0 4 2 2 0 0 0 0-4M19 5a2 2 0 1 0 0 4 2 2 0 0 0 0-4M7 17h8.5a2.75 2.75 0 0 0 0-5.5h-7a2.25 2.25 0 0 1 0-4.5H17",
    "orbit": "M12 9.5a2.5 2.5 0 1 0 0 5 2.5 2.5 0 0 0 0-5M20.3 8.5A9 9 0 1 0 21 12M20.5 4v4.5H16",
    "preview": "M8 5.5v13l10.5-6.5z",
    "discard": "M5 7h14M10 7V4.5h4V7M7 7l1 12.5h8L17 7M10.5 10.5v5.5M13.5 10.5v5.5",
    "places": "M12 21s7-6.2 7-11.3a7 7 0 1 0-14 0C5 14.8 12 21 12 21M12 7.2a2.5 2.5 0 1 0 0 5 2.5 2.5 0 0 0 0-5",
    "goto": "M20.5 3.5 3.5 10.5l7 3 3 7z",
    "start": "M6 21V4M6 4.5h11.5L15 8.5l2.5 4H6",
    "vehicle": "M4 16.5V13l1.9-5.2A2 2 0 0 1 7.8 6.5h8.4a2 2 0 0 1 1.9 1.3L20 13v3.5zM4 13h16M7 16.5V19M17 16.5V19",
    "weapon": "M12 5a7 7 0 1 0 0 14 7 7 0 0 0 0-14M12 2.5V7M12 17v4.5M2.5 12H7M17 12h4.5",
    "weather": "M7.5 18.5h9a4 4 0 0 0 .6-7.95A5.5 5.5 0 0 0 6.4 11.6a3.5 3.5 0 0 0 1.1 6.9z",
    "wanted": "m12 3 2.7 5.7 6.3.8-4.6 4.3 1.2 6.2L12 17l-5.6 3 1.2-6.2L3 9.5l6.3-.8z",
    "god": "M12 3l7.5 3v5.5c0 4.5-3 8-7.5 9.5-4.5-1.5-7.5-5-7.5-9.5V6z",
    "close": "M6 6l12 12M18 6 6 18",
    "search": "M11 4a7 7 0 1 0 0 14 7 7 0 0 0 0-14M16.5 16.5 21 21",
}


def stroke(path, color, width=1.7, view=24, fill="none"):
    return (f'<svg xmlns="http://www.w3.org/2000/svg" width="100%" height="100%" viewBox="0 0 {view} {view}" fill="{fill}" stroke="{color}" '
            f'stroke-width="{width}" stroke-linecap="round" stroke-linejoin="round"><path d="{path}"/></svg>')


def box(style):
    return f'<div style="position:absolute;inset:0;box-sizing:border-box;{style}"></div>'


def dot(size, color, ring="rgba(14,9,26,.9)", ring_width=4):
    return box(f"margin:{ring_width}px;border-radius:50%;background:{color};box-shadow:0 0 0 {ring_width}px {ring}")


logo = "data:image/png;base64," + base64.b64encode((ROOT / "frontend/public/logo.png").read_bytes()).decode()
STAR = ICONS["wanted"]
PICTURES = {
    "row": (518, 78, box(f"border-radius:26px;background:rgba(79,232,211,.13);border:1.5px solid rgba(79,232,211,.55)")),
    "row-place": (518, 64, box("border-radius:26px;background:rgba(79,232,211,.13);border:1.5px solid rgba(79,232,211,.55)")),
    "field": (500, 54, box("border-radius:27px;background:rgba(255,255,255,.09)")),
    "toast": (640, 56, box("border-radius:28px;background:rgba(16,11,28,.92)")),
    "recording": (640, 72, box("border-radius:36px;background:rgba(16,11,28,.92)")),
    "map-panel": (850, 788, box("border-radius:36px;background:#140e26")),
    "map-bar": (806, 82, box("border-radius:28px;background:rgba(16,11,28,.92)")),
    "map-button": (44, 44, box("border-radius:14px;background:rgba(16,11,28,.92)")),
    "button": (196, 54, box(f"border-radius:27px;background:{TEAL}")),
    "key-1": (44, 34, box("border-radius:9px;background:rgba(255,255,255,.15)")),
    "key-2": (64, 34, box("border-radius:9px;background:rgba(255,255,255,.15)")),
    "key-3": (92, 34, box("border-radius:9px;background:rgba(255,255,255,.15)")),
    "toggle-on": (50, 30, box(f"border-radius:15px;background:{TEAL}") + f'<div style="position:absolute;left:24px;top:4px;width:22px;height:22px;border-radius:50%;background:{INK}"></div>'),
    "toggle-off": (50, 30, box("border-radius:15px;background:rgba(255,255,255,.24)") + f'<div style="position:absolute;left:4px;top:4px;width:22px;height:22px;border-radius:50%;background:{WHITE}"></div>'),
    "star-on": (24, 24, stroke(STAR, AMBER, 1.6, fill=AMBER)),
    "star-off": (24, 24, stroke(STAR, "#a79fb6", 1.6)),
    "left": (16, 16, stroke("M10 3 5 8l5 5", TEAL, 2, 16)),
    "right": (16, 16, stroke("m6 3 5 5-5 5", TEAL, 2, 16)),
    "left-dim": (16, 16, stroke("M10 3 5 8l5 5", "#a79fb6", 2, 16)),
    "right-dim": (16, 16, stroke("m6 3 5 5-5 5", "#a79fb6", 2, 16)),
    "check": (18, 18, stroke("m3 8.5 3.2 3.2L13 5", "#6fe7ab", 2.2, 16)),
    "stop": (22, 22, dot(14, AMBER)),
    "stop-last": (28, 28, dot(20, "#fff3d6")),
    "playhead": (42, 42, dot(28, TEAL, "rgba(79,232,211,.28)", 7)),
    "record": (22, 22, dot(14, "#ff4d6d", "rgba(255,77,109,.3)")),
    "pin": (32, 32, box("margin:5px;border-radius:50%;background:#ffb020;border:3px solid #fff6e2;box-shadow:0 0 0 5px rgba(255,176,32,.35)")),
    "you": (28, 28, dot(16, "#ffffff", "rgba(79,232,211,.55)", 6)),
    "pointer": (28, 32, '<svg xmlns="http://www.w3.org/2000/svg" width="28" height="32" viewBox="0 0 28 32"><path d="M3 3v21.5l5.6-5.2 3.8 8.7 4.3-1.9-3.8-8.5h7.7z" fill="#fff" stroke="#0e091a" stroke-width="2.2" stroke-linejoin="round"/></svg>'),
    "place": (10, 10, dot(6, TEAL, "rgba(20,14,38,.9)", 2)),
    "track": (606, 4, box("border-radius:2px;background:linear-gradient(90deg,#ff8a5c,#ffc65c)")),
    "logo": (38, 38, f'<img src="{logo}" style="width:100%;height:100%;display:block">'),
    # Fades. Stretched when drawn, so they're small.
    "shade-left": (400, 4, box("background:linear-gradient(90deg,rgba(14,9,26,.94) 0,rgba(14,9,26,.86) 44%,rgba(14,9,26,.5) 70%,rgba(14,9,26,0) 100%)")),
    "shade-foot": (4, 200, box("background:linear-gradient(0deg,rgba(14,9,26,.95) 0,rgba(14,9,26,.82) 45%,rgba(14,9,26,0) 100%)")),
}
for name, path in ICONS.items():
    PICTURES[f"icon-{name}"] = (26, 26, stroke(path, DIM))
    PICTURES[f"icon-{name}-on"] = (26, 26, stroke(path, TEAL))


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    with sync_playwright() as p:
        browser = p.chromium.launch()
        page = browser.new_page(device_scale_factor=2)
        for name, (w, h, body) in PICTURES.items():
            page.set_viewport_size({"width": w, "height": h})
            page.set_content(f'<body style="margin:0;background:transparent"><div style="position:relative;width:{w}px;height:{h}px">{body}</div></body>')
            page.screenshot(path=str(OUT / f"{name}.png"), omit_background=True)
        browser.close()
    # The app's own typeface, as the plain font files the overlay can load.
    for weight, name in ((500, "Medium"), (700, "Bold")):
        font = TTFont(ROOT / "frontend/public/fonts/Manrope-Variable.woff2")
        font = instancer.instantiateVariableFont(font, {"wght": weight})
        font.flavor = None
        family = f"VIceBench HUD {name}"  # its own name: two weights of one file would clash
        for record in font["name"].names:
            if record.nameID in (1, 16):
                record.string = family
            elif record.nameID in (4, 6):
                record.string = family.replace(" ", "") if record.nameID == 6 else family
            elif record.nameID in (2, 17):
                record.string = "Regular"
        font["OS/2"].usWeightClass = weight
        font.save(OUT / f"font-{name.lower()}.ttf")


main()
