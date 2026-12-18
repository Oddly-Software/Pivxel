#!/usr/bin/env python3
"""Score art.png from a benchmark run: pass/fail plus metrics."""
import colorsys
import json
import math
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from pngio import read_png  # noqa: E402

PALETTE = [(0xD9, 0x77, 0x57), (0xB8, 0x5C, 0x3E), (0xE8, 0x95, 0x7A)]
SIZE = 32
MIN_OPAQUE = 60
MIN_PALETTE_FRAC = 0.6
MIN_RADIAL = 0.40
MAX_OPAQUE_FRAC = 0.55
CORNER = 3
RAY_COUNTS = range(8, 13)
CENTER = (SIZE - 1) / 2
MAX_CENTER_OFFSET = 3.0
PALETTE_DIST = 70
SYM_COLOR_DIST = 60


def _dist(a, b):
    return sum((a[i] - b[i]) ** 2 for i in range(3)) ** 0.5


def is_orange(c):
    h, s, v = colorsys.rgb_to_hsv(c[0] / 255, c[1] / 255, c[2] / 255)
    return 5 / 360 <= h <= 35 / 360 and s >= 0.25 and v >= 0.3


def downsample(w, h, px):
    """Return a 32x32 grid (list of rows) from a w x h image whose size is a multiple of 32."""
    f = w // SIZE
    return [[px[(y * f + f // 2) * w + (x * f + f // 2)] for x in range(SIZE)] for y in range(SIZE)]


def symmetry(grid):
    """4-fold symmetry 0..1: mean agreement with the x-flip, y-flip and 90-degree rotation."""
    n = len(grid)

    def same(p, q):
        po, qo = p[3] >= 128, q[3] >= 128
        if not po and not qo:
            return None
        if po != qo:
            return False
        return _dist(p, q) <= SYM_COLOR_DIST

    tfs = [lambda x, y: (n - 1 - x, y), lambda x, y: (x, n - 1 - y), lambda x, y: (n - 1 - y, x)]
    scores = []
    for tf in tfs:
        agree = total = 0
        for y in range(n):
            for x in range(n):
                x2, y2 = tf(x, y)
                r = same(grid[y][x], grid[y2][x2])
                if r is None:
                    continue
                total += 1
                agree += 1 if r else 0
        scores.append(agree / total if total else 0.0)
    return sum(scores) / len(scores)


def centroid(grid):
    """Centroid (x, y) of opaque pixels in pixel-index coordinates, or None."""
    pts = [(x, y) for y, row in enumerate(grid) for x, p in enumerate(row) if p[3] >= 128]
    if not pts:
        return None
    return sum(p[0] for p in pts) / len(pts), sum(p[1] for p in pts) / len(pts)


def radial_symmetry(grid, cen=None):
    """Best rotational self-overlap (IoU of opaque masks) over 8..12 fold rotations: (score, best_n)."""
    cen = cen or centroid(grid)
    if cen is None:
        return 0.0, 0
    n = len(grid)
    mask = [[p[3] >= 128 for p in row] for row in grid]
    best, best_n = 0.0, 0
    for k in RAY_COUNTS:
        a = 2 * math.pi / k
        ca, sa = math.cos(a), math.sin(a)
        inter = union = 0
        for y in range(n):
            for x in range(n):
                dx, dy = x - cen[0], y - cen[1]
                sx = int(round(cen[0] + dx * ca + dy * sa))
                sy = int(round(cen[1] - dx * sa + dy * ca))
                rot = 0 <= sx < n and 0 <= sy < n and mask[sy][sx]
                if rot and mask[y][x]:
                    inter += 1
                if rot or mask[y][x]:
                    union += 1
        v = inter / union if union else 0.0
        if v > best:
            best, best_n = v, k
    return best, best_n


def score_png(path):
    m = {"exists": os.path.exists(path), "size_ok": False, "opaque": 0, "opaque_frac": 0.0, "corners_clear": False, "palette_frac": 0.0,
         "symmetry": 0.0, "radial_symmetry": 0.0, "best_n": 0, "centroid": None, "centred": False,
         "width": 0, "height": 0, "pass": False, "reason": ""}
    if not m["exists"]:
        m["reason"] = "art.png missing"
        return m
    try:
        w, h, px = read_png(path)
    except Exception as exc:
        m["reason"] = "unreadable PNG: %s" % exc
        return m
    m["width"], m["height"] = w, h
    if w != h or w < SIZE or w % SIZE:
        m["reason"] = "size %dx%d is not a multiple of 32x32" % (w, h)
        return m
    m["size_ok"] = True
    grid = downsample(w, h, px)
    opaque = [p for row in grid for p in row if p[3] >= 128]
    m["opaque"] = len(opaque)
    m["opaque_frac"] = round(len(opaque) / (SIZE * SIZE), 3)
    m["corners_clear"] = all(grid[y][x][3] < 128 for cy in (0, SIZE - CORNER) for cx in (0, SIZE - CORNER)
                             for y in range(cy, cy + CORNER) for x in range(cx, cx + CORNER))
    if opaque:
        near = sum(1 for p in opaque if is_orange(p) or min(_dist(p, c) for c in PALETTE) <= PALETTE_DIST)
        m["palette_frac"] = round(near / len(opaque), 3)
    m["symmetry"] = round(symmetry(grid), 3)  # info only
    cen = centroid(grid)
    if cen:
        rs, bn = radial_symmetry(grid, cen)
        m["radial_symmetry"], m["best_n"] = round(rs, 3), bn
        m["centroid"] = [round(cen[0], 2), round(cen[1], 2)]
        m["centred"] = math.hypot(cen[0] - CENTER, cen[1] - CENTER) <= MAX_CENTER_OFFSET
    reasons = []
    if m["opaque"] < MIN_OPAQUE:
        reasons.append("only %d opaque pixels" % m["opaque"])
    if m["opaque"] > MAX_OPAQUE_FRAC * SIZE * SIZE:
        reasons.append("too filled (opaque_frac %.2f)" % m["opaque_frac"])
    if not m["corners_clear"]:
        reasons.append("corners not transparent")
    if m["palette_frac"] < MIN_PALETTE_FRAC:
        reasons.append("palette_frac %.2f" % m["palette_frac"])
    if m["radial_symmetry"] < MIN_RADIAL:
        reasons.append("radial_symmetry %.2f" % m["radial_symmetry"])
    if not m["centred"]:
        reasons.append("not centred (centroid %s)" % (m["centroid"],))
    m["pass"] = not reasons
    m["reason"] = "; ".join(reasons)
    return m


def score_run(out_dir):
    m = score_png(os.path.join(out_dir, "art.png"))
    m["project_saved"] = os.path.exists(os.path.join(out_dir, "art.pivxel"))
    m["success"] = bool(m["pass"] and m["project_saved"])
    if m["pass"] and not m["project_saved"]:
        m["reason"] = "art.pivxel missing"
    return m


if __name__ == "__main__":
    target = sys.argv[1] if len(sys.argv) > 1 else "."
    res = score_run(target if os.path.isdir(target) else os.path.dirname(target) or ".")
    print(json.dumps(res, indent=2))
    sys.exit(0 if res["success"] else 1)
