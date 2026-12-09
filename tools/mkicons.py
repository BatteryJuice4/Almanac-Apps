#!/usr/bin/env python3
"""Draws the apps' launcher icons (32 x 32, 1-bit) and writes them as plain PBM files.

Run after changing a drawing here: python3 tools/mkicons.py
"""
import math
import os

W = H = 32


def new():
    return [[0] * W for _ in range(H)]


def px(g, x, y):
    if 0 <= x < W and 0 <= y < H:
        g[y][x] = 1


def hline(g, x0, x1, y):
    for x in range(x0, x1 + 1):
        px(g, x, y)


def vline(g, x, y0, y1):
    for y in range(y0, y1 + 1):
        px(g, x, y)


def rect(g, x0, y0, x1, y1):
    hline(g, x0, x1, y0)
    hline(g, x0, x1, y1)
    vline(g, x0, y0, y1)
    vline(g, x1, y0, y1)


def fill(g, x0, y0, x1, y1, v=1):
    for y in range(y0, y1 + 1):
        for x in range(x0, x1 + 1):
            if 0 <= x < W and 0 <= y < H:
                g[y][x] = v


def line(g, x0, y0, x1, y1):
    n = max(abs(x1 - x0), abs(y1 - y0), 1)
    for i in range(n + 1):
        px(g, round(x0 + (x1 - x0) * i / n), round(y0 + (y1 - y0) * i / n))


def today():
    g = new()
    # A page of a desk calendar: a dark band along the top with two rings.
    rect(g, 3, 6, 28, 29)
    fill(g, 3, 6, 28, 10)
    for x in (9, 22):
        fill(g, x, 3, x + 1, 8, 0)
        vline(g, x - 1, 3, 8)
        vline(g, x + 2, 3, 8)
        hline(g, x - 1, x + 2, 3)
    # A small sun in the page's corner, and lines of the day beside and under it.
    cx, cy = 10, 17
    for y in range(cy - 2, cy + 3):
        for x in range(cx - 2, cx + 3):
            if (x - cx) ** 2 + (y - cy) ** 2 <= 5:
                px(g, x, y)
    for k in range(8):
        a = k * math.pi / 4
        px(g, round(cx + 4 * math.cos(a)), round(cy + 4 * math.sin(a)))
    hline(g, 17, 25, 15)
    hline(g, 17, 23, 18)
    hline(g, 7, 25, 23)
    hline(g, 7, 20, 26)
    return g


def powerlog():
    g = new()
    # A battery lying down, with a line of the charge over time across it.
    rect(g, 2, 8, 26, 25)
    rect(g, 3, 9, 25, 24)
    fill(g, 27, 13, 29, 20)
    pts = [(5, 13), (9, 15), (12, 14), (15, 19), (18, 21), (20, 12), (23, 13)]
    for (x0, y0), (x1, y1) in zip(pts, pts[1:]):
        line(g, x0, y0, x1, y1)
        line(g, x0, y0 + 1, x1, y1 + 1)
    return g


def write(path, g, comment):
    with open(path, "w") as f:
        f.write("P1\n# %s\n%d %d\n" % (comment, W, H))
        for row in g:
            f.write("".join(str(v) for v in row) + "\n")


here = os.path.dirname(os.path.abspath(__file__))
apps = os.path.join(here, "..", "apps")
write(os.path.join(apps, "today.pda", "icon.pbm"), today(), "Today")
write(os.path.join(apps, "powerlog.pda", "icon.pbm"), powerlog(), "Power Log")
print("mkicons: today.pda, powerlog.pda")
