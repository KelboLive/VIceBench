"""Brings the roads of src-tauri/hud-assets/map.jpg up to date with the tiles
roads.py traced, in the picture's own colors.

    python3 tools/map-roads/picture.py <the picture as it was> <folder of tiles>

Run roads.py first. The picture was made from an older edition of the same map,
so a few streets are missing from it and one island has been drawn again since.
"""
import sys

import cv2
import numpy as np
import roads

REDRAWN = [(1890, 1262, 2040, 1366)]
NEW = 3.5  # a road this many pixels from any on the picture isn't on it

ROAD, CITY, COUNTRY, SAND, SEA = ((154, 207, 255), (120, 80, 93), (94, 58, 63), (122, 96, 128), (66, 26, 31))


def recolored(im):
    """The tiles, in the picture's colors."""
    b, g, r = (im[..., i].astype(int) for i in range(3))
    out = np.empty_like(im)
    out[:] = CITY
    shade = np.clip((r - 217) / 217, -0.3, 0.15)[..., None]
    out = np.clip(out * (1 + shade), 0, 255).astype(np.uint8)
    out[(g - b > 40) & (g > r)] = COUNTRY
    out[(r - b > 60) & (r >= g)] = SAND
    out[b - r > 50] = SEA
    street, highway = roads.masks(im)
    out[street | highway] = ROAD
    return out


def main():
    picture = cv2.imread(sys.argv[1])
    big = cv2.resize(picture, None, fx=roads.SCALE, fy=roads.SCALE, interpolation=cv2.INTER_CUBIC)
    p = picture.astype(int)
    drawn = ((p[..., 2] > 170) & (p[..., 1] > 125) & (p[..., 2] - p[..., 0] > 25)).astype(np.uint8)
    away = cv2.resize(cv2.distanceTransform(1 - drawn, cv2.DIST_L2, 5), (big.shape[1], big.shape[0]))
    tiles = roads.stitched(sys.argv[2])
    street, highway = roads.masks(tiles)
    solid = (street | highway).astype(np.uint8)
    lines = np.zeros(solid.shape, np.uint8)
    for text in open('src-tauri/hud-assets/roads.txt'):
        v = np.array([int(n, 36) for n in text.strip().lstrip('>').split()]).reshape(-1, 2)
        cv2.polylines(lines, [np.rint(np.cumsum(v, 0) * roads.SCALE / 4).astype(int)], False, 1, 5)
    # Only the stretches that are missing, as wide as they really are.
    core = ((lines > 0) & (away > NEW)).astype(np.uint8)
    wide = cv2.dilate(core, roads.ball(7)) & (solid | lines)
    soft = cv2.GaussianBlur(wide.astype(np.float32), (0, 0), 0.8)[..., None]
    big = (big * (1 - soft) + np.array(ROAD) * soft).astype(np.uint8)
    for x0, y0, x1, y1 in REDRAWN:
        a, b, c, d = (n * roads.SCALE for n in (y0, y1, x0, x1))
        fade = np.zeros((b - a, d - c), np.float32)
        fade[18:-18, 18:-18] = 1
        fade = cv2.GaussianBlur(fade, (0, 0), 8)[..., None]
        big[a:b, c:d] = (big[a:b, c:d] * (1 - fade) + recolored(tiles[a:b, c:d]) * fade).astype(np.uint8)
    changed = cv2.resize(big, (roads.WIDE, roads.HIGH), interpolation=cv2.INTER_AREA)
    # Everything else stays as it was, to the pixel.
    same = cv2.dilate(cv2.resize(wide, (roads.WIDE, roads.HIGH), interpolation=cv2.INTER_AREA) + (cv2.resize(core, (roads.WIDE, roads.HIGH), interpolation=cv2.INTER_NEAREST)), roads.ball(3)) == 0
    for x0, y0, x1, y1 in REDRAWN:
        same[y0:y1, x0:x1] = False
    changed[same] = picture[same]
    cv2.imwrite('src-tauri/hud-assets/map.jpg', changed, [cv2.IMWRITE_JPEG_QUALITY, 86])


main()
