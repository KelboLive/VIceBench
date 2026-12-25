"""Traces the roads of the map for the route planners.

    python3 tools/map-roads/roads.py <folder of tiles> [<picture to check it with>]

(needs numpy, OpenCV, scipy and scikit-image). The tiles are zoom 5 of the
"yanis" map on https://map.gtadb.org (CC BY 4.0), named 5,<row>,<column>.jpg:
a metre to a pixel, with the game's 0, 0 at 16384, 16384.

It writes src-tauri/hud-assets/roads.txt, which the planner in the app
(frontend/src/tabs/scenes/planner/roads.ts) and the one in the game
(vicehook-plugin/route.h) both read. A line of it is a road from one junction
to the next: numbers in base 36, first where it starts (x, y), then the steps
from there, all in quarters of a pixel of src-tauri/hud-assets/map.jpg. Roads
that meet share an end. A > in front says it's one way, from start to end.
"""
import collections
import heapq
import os
import sys

import cv2
import numpy as np
from scipy import ndimage as nd
from scipy.spatial import cKDTree
from skimage.morphology import remove_small_holes, remove_small_objects, skeletonize

# Of map.jpg, in its pixels of 6 metres. This works at 2 metres to a pixel.
WIDE, HIGH = 2453, 3150
SCALE = 3
# Where map.jpg begins on the tiles' map, in metres.
LEFT, TOP = 16384 - 10800, 16384 - 9900
# Streets their own name hides: from junction to junction, in map.jpg's pixels.
HIDDEN = [((1934, 1425), (1954, 1420)), ((1932, 1436), (1954, 1428))]


def stitched(folder):
    out = np.zeros((HIGH * SCALE, WIDE * SCALE, 3), np.uint8)
    for name in sorted(os.listdir(folder)):
        if not name.startswith('5,'):
            continue
        _, row, column = (int(v) for v in name.split('.')[0].split(','))
        x, y = (column * 256 - LEFT) // 2, (row * 256 - TOP) // 2
        if x <= -128 or y <= -128 or x >= out.shape[1] or y >= out.shape[0]:
            continue
        tile = cv2.resize(cv2.imread(os.path.join(folder, name)), (128, 128), interpolation=cv2.INTER_AREA)
        a, b = max(0, y), max(0, x)
        c, d = min(out.shape[0], y + 128), min(out.shape[1], x + 128)
        out[a:c, b:d] = tile[a - y : c - y, b - x : d - x]
    return out


def ball(n):
    return cv2.getStructuringElement(cv2.MORPH_ELLIPSE, (2 * n + 1, 2 * n + 1))


def masks(im):
    """The streets, which are dark, and the highways, which are lighter."""
    low, high = im.min(2), im.max(2)
    gray = high - low < 16

    def solid(m, close, hole, small):
        m = cv2.morphologyEx(m.astype(np.uint8), cv2.MORPH_OPEN, ball(1))
        # The names along a road, and the tracks over it.
        m = cv2.morphologyEx(m, cv2.MORPH_CLOSE, ball(close)).astype(bool)
        m = remove_small_holes(m, max_size=hole)
        m = cv2.morphologyEx(m.astype(np.uint8), cv2.MORPH_OPEN, ball(1)).astype(bool)
        return remove_small_objects(m, max_size=small, connectivity=2)

    dark = gray & (low > 58) & (high < 98)
    # A name can hide a narrow street altogether. Its letters are small and
    # white, and have the street around them.
    _, which, stats, _ = cv2.connectedComponentsWithStats((gray & (low > 150)).astype(np.uint8) & cv2.dilate(dark.astype(np.uint8), ball(2)) & cv2.dilate((low > 225).astype(np.uint8), ball(1)), connectivity=8)
    letters = (stats[:, cv2.CC_STAT_AREA] < 60)[which] & (which > 0)
    near = cv2.boxFilter(dark.astype(np.float32), -1, (9, 9)) > 0.22
    streets = solid(dark | (letters & near), 2, 60, 120)
    highways = solid(gray & (low > 100) & (high < 132), 2, 30, 250)
    return streets, highways & ~streets


NEAR = [(-1, 0), (0, -1), (0, 1), (1, 0), (-1, -1), (-1, 1), (1, -1), (1, 1)]


def trace(bones):
    """Junctions, and the roads between them, out of a one pixel wide drawing."""
    on = set(zip(*map(np.ndarray.tolist, np.nonzero(bones))))

    def around(p):
        out = []
        for dy, dx in NEAR:
            q = (p[0] + dy, p[1] + dx)
            # A diagonal isn't one when there's a way round its corner.
            if q in on and (dy == 0 or dx == 0 or ((p[0] + dy, p[1]) not in on and (p[0], p[1] + dx) not in on)):
                out.append(q)
        return out

    links = {p: around(p) for p in on}
    ends = {p for p in on if len(links[p]) != 2}
    roads, seen = [], set()
    for a in sorted(ends):
        for b in links[a]:
            if (a, b) in seen:
                continue
            line = [a, b]
            while line[-1] not in ends:
                step = [q for q in links[line[-1]] if q != line[-2]]
                line.append(step[0])
            seen |= {(a, b), (line[-1], line[-2])}
            roads.append([(float(x), float(y)) for y, x in line])
    # Rings nothing joins.
    left = on - {(int(y), int(x)) for r in roads for x, y in r}
    while left:
        a = min(left)
        line = [a]
        while True:
            step = [q for q in links[line[-1]] if q in left and q not in line[-2:]]
            left.discard(line[-1])
            step = [q for q in step if q in left]
            if not step:
                break
            line.append(step[0])
        if len(line) > 30:
            half = len(line) // 2
            pts = [(float(x), float(y)) for y, x in line + [a]]
            roads += [pts[: half + 1], pts[half:]]
    return roads


def length(line):
    p = np.asarray(line)
    return float(np.hypot(*np.diff(p, axis=0).T).sum())


def ends_of(roads):
    at = collections.defaultdict(list)
    for i, r in enumerate(roads):
        at[r[0]].append((i, 0))
        at[r[-1]].append((i, -1))
    return at


def joined(roads):
    """Two roads that meet with no other are one."""
    roads = list(roads)
    while True:
        at = ends_of([r or [(None, i), (None, i)] for i, r in enumerate(roads)])
        done = True
        touched = set()
        for p, who in at.items():
            if p[0] is None or len(who) != 2 or who[0][0] == who[1][0] or touched & {who[0][0], who[1][0]}:
                continue
            (i, e), (j, f) = who
            a = roads[i][::-1] if e == 0 else roads[i]
            b = roads[j] if f == 0 else roads[j][::-1]
            if a[0] == b[-1]:
                continue  # would make a ring with no junction in it
            roads[i], roads[j] = a + b[1:], None
            touched |= {i, j}
            done = False
        roads = [r for r in roads if r]
        if done:
            return roads


def pruned(roads, wide, most):
    """Without the stubs a wide road leaves at its sides."""
    at = ends_of(roads)
    out = []
    for r in roads:
        loose = [e for e in (0, -1) if len(at[r[e]]) == 1]
        if len(loose) == 1:
            x, y = r[-1 if loose[0] == 0 else 0]
            if length(r) < max(most, 1.6 * wide[int(y), int(x)]):
                continue
        out.append(r)
    return joined(out)


def merged(roads, reach):
    """Junctions a few pixels apart are one."""
    at = sorted({p for r in roads for p in (r[0], r[-1])})
    group = {p: p for p in at}

    def head(p):
        while group[p] != p:
            p = group[p]
        return p

    for r in roads:
        if length(r) < reach and r[0] != r[-1]:
            group[head(r[0])] = head(r[-1])
    sums = collections.defaultdict(list)
    for p in at:
        sums[head(p)].append(p)
    spot = {p: tuple(np.mean(sums[head(p)], 0)) for p in at}
    out = []
    for r in roads:
        if head(r[0]) == head(r[-1]) and length(r) < 3 * reach:
            continue
        out.append([spot[r[0]], *r[1:-1], spot[r[-1]]])
    return joined(out)


def bridged(roads, reach, ok):
    """Over the gaps that names, signs and the grid leave: a road that stops
    goes on to one that lies ahead of it."""
    at = ends_of(roads)
    loose = []
    for p, who in at.items():
        if len(who) != 1:
            continue
        i, e = who[0]
        r = roads[i] if e == -1 else roads[i][::-1]
        back = r[max(0, len(r) - 28)]
        way = np.subtract(p, back)
        if np.hypot(*way) > 2:
            loose.append((p, i, way / np.hypot(*way)))
    points = [(q, i, k) for i, r in enumerate(roads) for k, q in enumerate(r)]
    tree = cKDTree([q for q, _, _ in points])
    facing = {p: way for p, _, way in loose}
    wishes = []
    for p, i, way in loose:
        best = None
        for n in tree.query_ball_point(p, reach):
            q, j, k = points[n]
            to = np.subtract(q, p)
            far = np.hypot(*to)
            if far < 0.5 or (j == i and (abs(k - (0 if roads[i][0] == p else len(roads[i]) - 1)) < 120)):
                continue
            ahead = float(to @ way) / far
            if q in facing:  # two loose ends that look at each other
                meets = -float(to @ facing[q]) / far
                if ahead < 0.8 or meets < 0.8:
                    if far > 12:
                        continue
                price = far * (1.6 - ahead) * 0.6
            else:
                if ahead < (0.9 if far > 20 else 0.6) or far > reach * 0.6:
                    continue
                price = far * (2 - ahead)
            if best is None or price < best[0]:
                best = (price, p, q, j, k)
        if best:
            wishes.append(best)
    cuts, taken = collections.defaultdict(set), set()
    new = []
    for price, p, q, j, k in sorted(wishes):
        if p in taken or not ok(p, q):
            continue
        taken.add(p)
        if q in facing:
            taken.add(q)
        if 0 < k < len(roads[j]) - 1:
            cuts[j].add(k)
        new.append([p, q])
    out = []
    for j, r in enumerate(roads):
        marks = [0, *sorted(cuts[j]), len(r) - 1]
        out += [r[a : b + 1] for a, b in zip(marks, marks[1:])]
    return joined(out + new), len(new)


def meeting(streets, highways, reach):
    """Where a street and a highway really meet: one of them stops at the
    other. Where neither does, one goes over the other."""
    both = [list(streets), list(highways)]
    made = []
    for own, other in ((1, 0), (0, 1)):
        at, there = ends_of(both[own]), ends_of(both[other])
        points = [(q, j, k) for j, r in enumerate(both[other]) for k, q in enumerate(r)]
        tree = cKDTree([q for q, _, _ in points])
        cuts = collections.defaultdict(set)
        for p, who in at.items():
            if len(who) != 1:
                continue
            i, e = who[0]
            r = both[own][i] if e == -1 else both[own][i][::-1]
            back = r[max(0, len(r) - 28)]
            way = np.subtract(p, back)
            way = way / max(1e-6, np.hypot(*way))
            best = None
            for n in tree.query_ball_point(p, reach):
                q, j, k = points[n]
                to = np.subtract(q, p)
                far = float(np.hypot(*to))
                if far > 9 and float(to @ way) / far < 0.5:
                    continue
                price = far * (0.5 if len(there.get(q, ())) == 1 else 1)
                if best is None or price < best[0]:
                    best = (price, q, j, k)
            if best is None:
                continue
            _, q, j, k = best
            if 0 < k < len(both[other][j]) - 1:
                cuts[j].add(k)
            made.append([p, q])
        both[other] = [r[a : b + 1] for j, r in enumerate(both[other])
                       for marks in [[0, *sorted(cuts[j]), len(r) - 1]] for a, b in zip(marks, marks[1:])]
    return both[0], both[1], made


def one_way(roads):
    """Which way each highway goes: the other side of it is on the left."""
    at, way, owner = [], [], []
    for i, r in enumerate(roads):
        p = np.asarray(r)
        if len(p) < 16:
            continue
        t = p[np.minimum(np.arange(len(p)) + 8, len(p) - 1)] - p[np.maximum(np.arange(len(p)) - 8, 0)]
        t = t / np.maximum(1e-6, np.hypot(*t.T))[:, None]
        at.append(p), way.append(t), owner.append(np.full(len(p), i))
    at, way, owner = np.concatenate(at), np.concatenate(way), np.concatenate(owner)
    tree = cKDTree(at)
    out = [0] * len(roads)
    for i in range(len(roads)):
        mine = np.nonzero(owner == i)[0]
        if len(mine) < 40:
            continue
        sides = np.zeros(2)
        for n in mine[::5]:
            near = [m for m in tree.query_ball_point(at[n], 30) if owner[m] != i and abs(way[m] @ way[n]) > 0.94]
            to = at[near] - at[n] if near else np.zeros((0, 2))
            # y goes down the picture, so this is positive on the right.
            side = way[n][0] * to[:, 1] - way[n][1] * to[:, 0]
            sides += (side < -5).any(), (side > 5).any()
        sides /= len(mine[::5])
        if sides[0] > 0.6 and sides[1] < 0.35:
            out[i] = 1
        elif sides[1] > 0.6 and sides[0] < 0.35:
            out[i] = -1
    return out


def short_cuts(roads, reach):
    """A road that stops just short of another, with a long way round to it,
    was cut by something drawn over it."""
    at = ends_of(roads)
    long = [length(r) for r in roads]

    def around(p, most):
        far, todo = {p: 0.0}, [(0.0, p)]
        while todo:
            c, n = heapq.heappop(todo)
            if c > far[n] or c > most:
                continue
            for i, e in at[n]:
                m, d = roads[i][-1 if e == 0 else 0], c + long[i]
                if d < far.get(m, 1e9):
                    far[m] = d
                    heapq.heappush(todo, (d, m))
        return far

    points = [(q, i, k) for i, r in enumerate(roads) for k, q in enumerate(r)]
    tree = cKDTree([q for q, _, _ in points])
    cuts, new, joined_up = collections.defaultdict(set), [], set()
    for p, who in at.items():
        if len(who) != 1 or p in joined_up:
            continue
        far, best = around(p, 900), None
        for n in tree.query_ball_point(p, reach):
            q, j, k = points[n]
            gap = float(np.hypot(*np.subtract(q, p)))
            round_ = min(far.get(roads[j][0], 1e9), far.get(roads[j][-1], 1e9))
            if j != who[0][0] and round_ > max(180, 6 * gap) and (best is None or gap < best[0]):
                best = (gap, q, j, k)
        if best:
            _, q, j, k = best
            if 0 < k < len(roads[j]) - 1:
                cuts[j].add(k)
            joined_up |= {p, q}
            new.append([p, q])
    out = []
    marked = []
    for j, r in enumerate(roads):
        marks = [0, *sorted(cuts[j]), len(r) - 1]
        out += [r[a : b + 1] for a, b in zip(marks, marks[1:])]
        marked += [j] * (len(marks) - 1)
    return out, marked, new


def pieces(roads):
    at, seen, out = ends_of(roads), set(), []
    for i in range(len(roads)):
        if i in seen:
            continue
        todo, group = [i], []
        seen.add(i)
        while todo:
            n = todo.pop()
            group.append(n)
            for e in (0, -1):
                for m, _ in at[roads[n][e]]:
                    if m not in seen:
                        seen.add(m)
                        todo.append(m)
        out.append(group)
    return sorted(out, key=lambda g: -sum(length(roads[n]) for n in g))


def smooth(line):
    """Rid of the staircase, ends kept, and only the points it needs."""
    p = np.asarray(line)
    steps = np.r_[0, np.cumsum(np.hypot(*np.diff(p, axis=0).T))]
    n = max(2, int(steps[-1] / 3) + 1)
    even = np.linspace(0, steps[-1], n)
    q = np.c_[np.interp(even, steps, p[:, 0]), np.interp(even, steps, p[:, 1])]
    if n > 6:
        # Mirrored through its ends, so they stay where they are.
        pad = min(n - 1, 12)
        full = np.r_[2 * q[0] - q[pad:0:-1], q, 2 * q[-1] - q[-2 : -pad - 2 : -1]]
        q = nd.gaussian_filter1d(full, min(2.5, n / 6), axis=0)[pad:-pad]
    q[0], q[-1] = p[0], p[-1]

    def thin(a, b):
        if b - a < 2:
            return []
        way = q[b] - q[a]
        long = np.hypot(*way)
        rel = q[a + 1 : b] - q[a]
        off = np.abs(rel[:, 0] * way[1] - rel[:, 1] * way[0]) / long if long > 0 else np.hypot(*rel.T)
        k = int(off.argmax())
        if off[k] < 1.1:
            return []
        k += a + 1
        return [*thin(a, k), k, *thin(k, b)]

    return q[[0, *thin(0, n - 1), n - 1]]


def base36(n):
    digits, sign, n = '', '-' if n < 0 else '', abs(n)
    while n or not digits:
        digits, n = '0123456789abcdefghijklmnopqrstuvwxyz'[n % 36] + digits, n // 36
    return sign + digits


def network(road, stub):
    wide = cv2.distanceTransform(road.astype(np.uint8), cv2.DIST_L2, 5)
    roads = pruned(merged(joined(trace(skeletonize(road))), 9), wide, stub)
    # Nothing on the map is that short and alone, once its gaps are closed.
    for reach, least in ((16, 12), (40, 16), (100, 20), (130, 60), (130, 60)):
        roads = [roads[n] for g in pieces(roads) if sum(length(roads[n]) for n in g) >= least for n in g]
        roads, n = bridged(roads, reach, lambda p, q: True)
        roads = pruned(merged(roads, 9), wide, stub if reach > 40 else 6)
        print(n, 'gaps closed at', reach)
    return roads


def main():
    streets, highways = masks(stitched(sys.argv[1]))
    streets, highways = network(streets, 14), network(highways, 24)
    streets, highways, joins = meeting(streets, highways, 24)
    ways = [0] * len(streets) + one_way(highways) + [0] * len(joins)
    roads = streets + highways + joins
    fast = [False] * len(streets) + [True] * len(highways) + [False] * len(joins)
    roads, which, late = short_cuts(roads, 66)
    ways = [ways[n] for n in which] + [0] * len(late)
    fast = [fast[n] for n in which] + [False] * len(late)
    roads += late
    print(len(late), 'dead ends joined up')
    while True:  # parts that all but touch
        groups = pieces(roads)
        first = [(q, n, k) for n in groups[0] for k, q in enumerate(roads[n])]
        tree, best = cKDTree([q for q, _, _ in first]), None
        for g in groups[1:]:
            if sum(length(roads[n]) for n in g) < 400:
                continue
            for n in g:
                gaps, near = tree.query(roads[n])
                k = int(gaps.argmin())
                if gaps[k] < 20 and (best is None or gaps[k] < best[0]):
                    best = (gaps[k], n, k, *first[near[k]][1:])
        if best is None:
            break
        _, n, k, m, j = best
        roads.append([roads[n][k], roads[m][j]])
        ways, fast = [*ways, 0], [*fast, False]
        for i, c in ((n, k), (m, j)):
            if 0 < c < len(roads[i]) - 1:
                roads.append(roads[i][c:])
                roads[i] = roads[i][: c + 1]
                ways.append(ways[i])
                fast.append(fast[i])
    at = list(ends_of(roads))
    for pair in HIDDEN:
        roads.append([min(at, key=lambda q: np.hypot(q[0] - x * SCALE, q[1] - y * SCALE)) for x, y in pair])
        ways, fast = [*ways, 0], [*fast, False]
    groups = pieces(roads)
    print([round(sum(length(roads[n]) for n in g)) for g in groups[:40]], len(groups))
    for g in groups[1:16]:
        print(tuple(round(v / SCALE) for v in roads[g[0]][0]), end=' ')
    keep = [n for g in groups if sum(length(roads[n]) for n in g) >= 400 for n in g]
    ways, fast = [ways[n] for n in keep], [fast[n] for n in keep]
    roads = [smooth(roads[n]) for n in keep]
    lines = []
    for r, way in zip(roads, ways):
        if way < 0:
            r = r[::-1]
        q = np.rint((r + 0.5) / SCALE * 4).astype(int)
        keep = [q[0]] + [b for a, b in zip(q, q[1:]) if (a != b).any()]
        if len(keep) < 2:
            continue
        lines.append(('>' if way else '') + ' '.join(base36(int(v)) for v in [*keep[0], *np.diff(keep, axis=0).ravel()]))
    text = '\n'.join(sorted(lines)) + '\n'
    open('src-tauri/hud-assets/roads.txt', 'w', newline='\n').write(text)
    print(len(lines), 'roads', len(text), 'bytes', round(sum(map(length, roads)) * 2 / 1000), 'km')
    if len(sys.argv) > 2:
        im = cv2.resize(stitched(sys.argv[1]), None, fx=2 / 3, fy=2 / 3, interpolation=cv2.INTER_AREA)
        im = im // 3 * 2
        count = collections.Counter()
        for r, way, quick in zip(roads, ways, fast):
            q = np.rint((r + 0.5) * 2 / 3).astype(int)
            color = (230, 255, 0) if not quick else (255, 0, 255) if way else (255, 160, 60)
            cv2.polylines(im, [q], False, color, 1, cv2.LINE_AA)
            count.update([tuple(map(int, q[0])), tuple(map(int, q[-1]))])
        for p, n in count.items():
            cv2.circle(im, p, 2, (60, 60, 255) if n == 1 else (255, 255, 255), -1)
        cv2.imwrite(sys.argv[2], im)


if __name__ == '__main__':
    main()
