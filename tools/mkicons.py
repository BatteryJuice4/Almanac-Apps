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


def passwords():
    g = new()
    # A padlock: the shackle over a solid body with a keyhole.
    for y in range(4, 15):
        for x in range(9, 23):
            d = ((x - 15.5) ** 2 + (y - 13) ** 2) ** 0.5
            if 4.6 <= d <= 7.4 and y <= 13:
                px(g, x, y)
    vline(g, 8, 13, 16)
    vline(g, 9, 13, 16)
    vline(g, 22, 13, 16)
    vline(g, 23, 13, 16)
    fill(g, 5, 16, 26, 29)
    fill(g, 14, 19, 17, 23, 0)
    fill(g, 15, 23, 16, 26, 0)
    return g


def journal():
    g = new()
    # A spiral notebook: a cover with rings down its left edge and lines of writing.
    rect(g, 7, 3, 27, 29)
    rect(g, 8, 4, 26, 28)
    for y in range(6, 28, 4):
        hline(g, 4, 9, y)
        px(g, 4, y + 1)
        hline(g, 4, 9, y + 2)
    for y, x1 in ((9, 23), (13, 23), (17, 20), (21, 23), (25, 17)):
        hline(g, 12, x1, y)
    return g


def flashcards():
    g = new()
    # Two cards, one behind the other, with a question mark on the front one.
    rect(g, 10, 4, 29, 21)
    fill(g, 3, 10, 22, 28, 0)
    rect(g, 3, 10, 22, 28)
    rect(g, 4, 11, 21, 27)
    for x, y in ((10, 15), (11, 14), (12, 14), (13, 14), (14, 14), (15, 15), (15, 16),
                 (14, 17), (13, 18), (12, 19), (12, 20), (12, 23)):
        px(g, x, y)
        px(g, x + 1, y)
    return g


def sky():
    g = new()
    # A sun with rays, and a crescent moon above it to the right.
    cx, cy = 12, 19
    for y in range(H):
        for x in range(W):
            if (x - cx) ** 2 + (y - cy) ** 2 <= 20:
                px(g, x, y)
    for k in range(8):
        a = k * math.pi / 4
        for r in (7, 8, 9):
            px(g, round(cx + r * math.cos(a)), round(cy + r * math.sin(a)))
    mx, my = 24, 8
    for y in range(H):
        for x in range(W):
            inside = (x - mx) ** 2 + (y - my) ** 2 <= 30
            bite = (x - mx - 3) ** 2 + (y - my + 2) ** 2 <= 24
            if inside and not bite:
                px(g, x, y)
    return g


def cards():
    g = new()
    # Two playing cards fanned: a spade on the front one.
    rect(g, 12, 3, 28, 25)
    fill(g, 4, 7, 20, 29, 0)
    rect(g, 4, 7, 20, 29)
    rect(g, 5, 8, 19, 28)
    spade = ["...#...", "..###..", ".#####.", "#######", "#######", "...#...", "..###.."]
    for y, row in enumerate(spade):
        for x, ch in enumerate(row):
            if ch == "#":
                px(g, 9 + x, 14 + y)
    return g


def tens():
    g = new()
    # A 3 x 3 block of number tiles, a path of three reversed.
    for ty in range(3):
        for tx in range(3):
            x, y = 2 + tx * 10, 2 + ty * 10
            rect(g, x, y, x + 8, y + 8)
            if (tx, ty) in ((0, 0), (1, 0), (1, 1)):
                fill(g, x, y, x + 8, y + 8, 1)
    return g


def browser():
    g = new()
    # A globe: its outline, three meridians and three lines of latitude.
    cx, cy, r = 15.5, 16.5, 12.5
    for k in range(360):
        a = math.radians(k)
        px(g, round(cx + r * math.cos(a)), round(cy + r * math.sin(a)))
        px(g, round(cx + r * 0.45 * math.cos(a)), round(cy + r * math.sin(a)))
    vline(g, 15, 4, 29)
    vline(g, 16, 4, 29)
    for y, w in ((10, 10), (16, 12), (23, 10)):
        hline(g, round(cx - w), round(cx + w), y)
    return g


def feeds():
    g = new()
    # The usual feed sign: a dot in the corner and two quarter rings round it.
    cx, cy = 7, 25
    for y in range(32):
        for x in range(32):
            d = math.hypot(x - cx, y - cy)
            ring = x >= cx - 2 and y <= cy + 2 and (9.0 <= d <= 12.5 or 17.0 <= d <= 20.5)
            if d <= 3.3 or ring:
                px(g, x, y)
    return g


def davsync():
    g = new()
    # A calendar page inside two arrows going round: syncing.
    rect(g, 10, 10, 21, 21)
    fill(g, 10, 10, 21, 13)
    for x in (13, 16, 19):
        for y in (16, 19):
            px(g, x, y)
    cx = cy = 15.5
    for y in range(32):
        for x in range(32):
            d = math.hypot(x - cx, y - cy)
            a = math.degrees(math.atan2(y - cy, x - cx)) % 360
            # the top arc runs left to right, the bottom one right to left
            if 12.0 <= d <= 14.2 and (205 <= a <= 340 or 25 <= a <= 160):
                px(g, x, y)
    # their heads: at the top arc's right end pointing down, the bottom's left end up
    for i in range(4):
        hline(g, 24 + i, 30 - i, 12 + i)
        hline(g, 1 + i, 7 - i, 19 - i)
    return g


def line(g, x0, y0, x1, y1):
    n = max(abs(x1 - x0), abs(y1 - y0))
    for i in range(n + 1):
        px(g, round(x0 + (x1 - x0) * i / n), round(y0 + (y1 - y0) * i / n))


def maps():
    g = new()
    # A folded paper map (three panels, the middle one lower), a dotted route across it
    # and a pin at its end.
    top = [(2, 8), (11, 5), (20, 8), (29, 5)]
    bot = [(2, 28), (11, 25), (20, 28), (29, 25)]
    for i in range(3):
        line(g, *top[i], *top[i + 1])
        line(g, *bot[i], *bot[i + 1])
    for (x0, y0), (x1, y1) in zip(top, bot):
        line(g, x0, y0, x1, y1)
    for i, x in enumerate(range(5, 19)):
        if i % 2 == 0:
            px(g, x, 22 - (x - 5) // 2)
    # the pin: a round head with a hole and its point, with paper round it
    cx, cy = 22, 11
    point = [(cy + 4 + i, w) for i, w in enumerate((3, 2, 2, 1, 1, 0))]
    for y in range(32):
        for x in range(32):
            if math.hypot(x - cx, y - cy) <= 6.2:
                g[y][x] = 0
    for y, w in point:
        fill(g, cx - w - 1, y, cx + w + 1, y, 0)
    for y in range(32):
        for x in range(32):
            d = math.hypot(x - cx, y - cy)
            if 1.6 < d <= 4.6:
                g[y][x] = 1
    for y, w in point:
        hline(g, cx - w, cx + w, y)
    return g


def dictionary():
    g = new()
    # A thick book: a dark spine, the cover with "Aa" on it, the pages' edge.
    fill(g, 5, 3, 8, 28)
    rect(g, 8, 3, 23, 28)
    vline(g, 25, 5, 29)
    hline(g, 24, 25, 4)
    hline(g, 9, 25, 29)
    for y in range(7, 28, 3):
        px(g, 24, y)
    # "A"
    line(g, 10, 21, 13, 9)
    line(g, 13, 9, 16, 21)
    line(g, 11, 21, 13, 12)
    line(g, 13, 12, 15, 21)
    hline(g, 12, 15, 17)
    # "a"
    for y in range(32):
        for x in range(32):
            d = math.hypot(x - 19.5, y - 19)
            if 1.1 < d <= 2.4:
                px(g, x, y)
    vline(g, 21, 16, 21)
    return g


def habits():
    g = new()
    # A calendar page, its days ticked off: a run of checks, one day still empty.
    rect(g, 3, 4, 28, 28)
    fill(g, 3, 4, 28, 9)               # the top bar
    vline(g, 9, 2, 6)                  # the rings
    vline(g, 22, 2, 6)
    done = [(0, 0), (1, 0), (2, 0), (0, 1), (1, 1), (2, 1), (0, 2), (1, 2)]
    for r in range(3):
        for c in range(3):
            x, y = 6 + c * 7, 12 + r * 5
            if (c, r) in done:         # a tick
                px(g, x + 1, y + 2)
                px(g, x + 2, y + 3)
                line(g, x + 3, y + 2, x + 5, y)
            else:
                rect(g, x, y, x + 4, y + 3)
    return g


def sheets():
    g = new()
    # A grid of cells: a dark heading row, a row-number column, a total under a line.
    rect(g, 3, 4, 28, 27)
    fill(g, 3, 4, 28, 8)
    for x in (8, 18):
        vline(g, x, 4, 27)
    for y in (13, 18, 23):
        hline(g, 3, 28, y)
    hline(g, 9, 28, 22)               # the total's double line
    # little bars of "text" and right-aligned "numbers"
    for y in (10, 15, 20):
        hline(g, 10, 15, y + 1)
        hline(g, 22, 26, y + 1)
    hline(g, 21, 26, 25)
    return g


def recipes():
    g = new()
    # A cooking pot with handles and a lid, steam rising.
    rect(g, 6, 15, 25, 27)             # the pot
    fill(g, 6, 15, 25, 16)             # its rim
    hline(g, 3, 5, 18)                 # handles
    hline(g, 26, 28, 18)
    hline(g, 7, 24, 13)                # the lid
    hline(g, 9, 22, 12)
    fill(g, 14, 10, 17, 11)            # its knob
    for x0 in (10, 15, 20):            # steam: little S curves
        px(g, x0, 8)
        px(g, x0 + 1, 7)
        px(g, x0 + 1, 6)
        px(g, x0, 5)
        px(g, x0, 4)
        px(g, x0 + 1, 3)
    return g


KNIGHT = [
        "...................",
        "...................",
        "........#.#........",
        ".......#####.......",
        "......########.....",
        ".....##########....",
        "....#####.######...",
        "...#############...",
        "..######.#######...",
        "..####..########...",
        "...##..########....",
        "......########.....",
        ".....#########.....",
        "....##########.....",
        "...###########.....",
        "..#############....",
        "..#############....",
        "...................",
        "...................",
]


def chess():
    g = new()
    # The Chess app's own knight (apps/chess.pda's drawing), as an outline, on a base.
    on = {(x, y) for y, r in enumerate(KNIGHT) for x, c in enumerate(r) if c == "#"}
    for (x, y) in on:
        inner = all((x + a, y + b) in on for a in (-1, 0, 1) for b in (-1, 0, 1))
        if not inner:
            px(g, x + 6, y + 8)
    fill(g, 7, 25, 24, 26)
    return g


def mines():
    g = new()
    # A mine: a round body with eight spikes and a glint, on a cell's corner.
    cx, cy = 15.5, 15.5
    for y in range(32):
        for x in range(32):
            if math.hypot(x - cx, y - cy) <= 7.2:
                px(g, x, y)
    for (dx, dy) in [(1, 0), (0, 1), (1, 1), (1, -1)]:
        for t in range(-11, 12):
            if abs(t) > 6:
                px(g, int(cx + 0.5 + dx * t), int(cy + 0.5 + dy * t))
    for (x, y) in [(12, 12), (13, 12), (12, 13), (13, 13)]:
        g[y][x] = 0
    return g


def mancala():
    g = new()
    # A sowing board: a store at each end, two rows of three pits, seeds in some.
    def frame(x0, y0, x1, y1):
        for x in range(x0 + 1, x1):
            px(g, x, y0); px(g, x, y1)
        for y in range(y0 + 1, y1):
            px(g, x0, y); px(g, x1, y)
    frame(0, 6, 31, 25)                       # the board
    frame(2, 9, 6, 22); frame(25, 9, 29, 22)  # the stores
    for i in range(3):
        x = 9 + i * 5
        frame(x, 9, x + 3, 14); frame(x, 17, x + 3, 22)
    for (x, y) in [(10, 11), (15, 19), (20, 11), (21, 19), (4, 15), (4, 18), (27, 12)]:
        px(g, x, y); px(g, x, y + 1)
    return g


def bible():
    g = new()
    # A closed book, its cover dark with a light cross on it, the pages' edge at the
    # right and a ribbon hanging out at the bottom.
    fill(g, 6, 2, 22, 27)
    fill(g, 8, 2, 8, 27, 0)  # the spine's fold, light
    fill(g, 15, 7, 16, 22, 0)
    fill(g, 11, 11, 20, 12, 0)
    vline(g, 25, 4, 29)
    hline(g, 23, 25, 3)
    for y in range(6, 28, 3):
        px(g, 24, y)
    hline(g, 8, 25, 29)
    fill(g, 18, 28, 19, 31)
    g[31][19] = 0
    return g


def trips():
    g = new()
    # A suitcase with straps, its handle up and a tag hanging from it.
    rect(g, 2, 10, 29, 28)
    rect(g, 3, 11, 28, 27)
    fill(g, 7, 11, 9, 27)
    fill(g, 22, 11, 24, 27)
    rect(g, 11, 5, 20, 10)
    rect(g, 12, 6, 19, 10)
    fill(g, 13, 7, 18, 9, 0)
    rect(g, 13, 15, 18, 22)
    hline(g, 15, 16, 17)
    vline(g, 15, 10, 15)
    return g


def crossword():
    g = new()
    # A corner of a grid: four by four squares, some dark, one with a letter.
    for i in range(5):
        hline(g, 2, 30, 2 + 7 * i)
        vline(g, 2 + 7 * i, 2, 30)
    for c, r in ((1, 0), (3, 1), (0, 2), (2, 3)):
        fill(g, 2 + 7 * c, 2 + 7 * r, 9 + 7 * c, 9 + 7 * r)
    for c, r, bits in ((1, 1, ("010", "101", "111", "101")), (2, 2, ("110", "101", "101", "110"))):
        for y, row in enumerate(bits):
            for x, b in enumerate(row):
                if b == "1":
                    px(g, 4 + 7 * c + x, 4 + 7 * r + y)
    return g


def timesheet():
    g = new()
    # A sheet with lines of hours, and a clock over its corner.
    rect(g, 3, 2, 22, 29)
    for y in (7, 12, 17, 22):
        hline(g, 6, 13, y)
        hline(g, 16, 19, y)
    for y in range(12, 32):
        for x in range(12, 32):
            d = math.hypot(x - 21.5, y - 21.5)
            if d < 10:
                g[y][x] = 1 if d > 7.8 else 0
    vline(g, 21, 16, 22)
    hline(g, 21, 26, 22)
    return g


def authenticator():
    g = new()
    # A padlock with six code digits as dots under it.
    for y in range(3, 14):
        for x in range(7, 25):
            d = math.hypot(x - 15.5, y - 13)
            if 6.5 < d < 9 and y <= 13:
                g[y][x] = 1
    rect(g, 4, 13, 27, 25)
    fill(g, 5, 14, 27, 25)
    for y in range(17, 22):
        for x in range(14, 18):
            g[y][x] = 0
    for i in range(6):
        x = 3 + i * 4 + (2 if i >= 3 else 0)
        fill(g, x, 28, x + 2, 30)
    return g


def metronome():
    g = new()
    # The pyramid with its pendulum swung to the right.
    for y in range(3, 29):
        d = 4 + (y - 3) * 8 // 25
        g[y][15 - d] = g[y][16 + d] = 1
        g[y][14 - d + 1] = 1
    hline(g, 11, 20, 2)
    hline(g, 3, 28, 28)
    hline(g, 3, 28, 29)
    hline(g, 5, 26, 21)
    for y in range(5, 21):
        x = 15 + (20 - y) * 6 // 15
        g[y][x] = g[y][x + 1] = 1
    rect(g, 17, 9, 22, 13)
    for y in range(10, 13):
        hline(g, 17, 22, y)
    return g


def tuner():
    g = new()
    # A tuning fork, sounding.
    for y in range(3, 17):
        hline(g, 11, 12, y)
        hline(g, 19, 20, y)
    for y in range(15, 22):
        for x in range(32):
            d = math.hypot(x - 15.5, y - 15)
            if 3 <= d < 5.4:
                g[y][x] = 1
    for y in range(19, 30):
        hline(g, 15, 16, y)
    for r in (6, 9):
        for y in range(4, 15):
            e = int(math.sqrt(max(0, 36 - (y - 9) ** 2)) / 2)
            g[y][11 - r + 3 - e] = 1
            g[y][20 + r - 3 + e] = 1
    return g


def transit():
    g = new()
    # A bus from the front, and the sign of its stop.
    for x0, x1, y0, y1 in ((2, 19, 7, 25),):
        for x in range(x0 + 1, x1):
            g[y0][x] = g[y1][x] = 1
        for y in range(y0 + 1, y1):
            g[y][x0] = g[y][x1] = 1
    hline(g, 6, 15, 9)  # where it goes
    for y in range(11, 18):  # the windscreen
        hline(g, 4, 17, y)
    for y in range(12, 17):
        g[y][10] = g[y][11] = 0
    for y in (20, 21, 22):  # lamps
        hline(g, 4, 6, y)
        hline(g, 15, 17, y)
    hline(g, 9, 12, 22)
    for y in (26, 27, 28):  # wheels
        hline(g, 4, 6, y)
        hline(g, 15, 17, y)
    for y in range(2, 12):  # the sign
        for x in range(21, 31):
            if math.hypot(x - 25.5, y - 6.5) < 5:
                g[y][x] = 1
    for x in range(23, 29):
        g[6][x] = g[7][x] = 0
    for y in range(12, 29):
        hline(g, 25, 26, y)
    hline(g, 22, 29, 29)
    return g


def wiki():
    g = new()
    # A globe of lines over an open book: the world's knowledge, kept in pages.
    for y in range(32):
        for x in range(32):
            d = math.hypot(x - 15.5, y - 10.5)
            if 8.3 < d <= 9.5:
                px(g, x, y)
            # a meridian: an ellipse half as wide
            e = math.hypot((x - 15.5) * 2.2, y - 10.5)
            if 8.6 < e <= 10.4 and d <= 9:
                px(g, x, y)
    hline(g, 8, 23, 10)      # the equator
    hline(g, 9, 22, 6)       # two parallels
    hline(g, 9, 22, 15)
    vline(g, 15, 2, 19)      # the middle meridian
    # the book: two pages bending down to the spine
    for i in range(14):
        px(g, 1 + i, 22 + (i > 9) * (i - 9) // 2)
        px(g, 30 - i, 22 + (i > 9) * (i - 9) // 2)
    hline(g, 1, 14, 29)
    hline(g, 17, 30, 29)
    vline(g, 1, 22, 29)
    vline(g, 30, 22, 29)
    vline(g, 15, 24, 29)
    vline(g, 16, 24, 29)
    for y in (25, 27):       # lines of text
        hline(g, 4, 12, y)
        hline(g, 19, 27, y)
    return g


def tides():
    g = new()
    # A crescent moon pulling on the sea: two waves, the water filled below the lower one.
    for y in range(32):
        for x in range(32):
            if math.hypot(x - 21.5, y - 6.0) <= 5.2 and math.hypot(x - 24.0, y - 4.5) > 4.4:
                px(g, x, y)
    for x in range(32):
        a = 15 + round(2.2 * math.sin((x + 2) * math.pi / 8))
        px(g, x, a)
        px(g, x, a + 1)
        b = 23 + round(2.2 * math.sin((x + 6) * math.pi / 8))
        px(g, x, b)
        px(g, x, b + 1)
        for y in range(b + 2, 32):
            if (x + y) % 2 == 0:
                px(g, x, y)
    # an arrow up and down at the left: the tide rising and falling
    vline(g, 4, 2, 11)
    for i in range(1, 4):
        px(g, 4 - i, 2 + i)
        px(g, 4 + i, 2 + i)
        px(g, 4 - i, 11 - i)
        px(g, 4 + i, 11 - i)
    return g


def medicines():
    g = new()
    # A capsule lying across, half filled, and a small round tablet with its score line.
    for y in range(32):
        for x in range(32):
            # the capsule: a rounded bar from (5, 21) to (20, 6), 6 pixels thick
            ax, ay, bx, by = 6.0, 17.0, 17.0, 6.0
            t = max(0.0, min(1.0, ((x - ax) * (bx - ax) + (y - ay) * (by - ay)) / ((bx - ax) ** 2 + (by - ay) ** 2)))
            d = math.hypot(x - (ax + t * (bx - ax)), y - (ay + t * (by - ay)))
            if d <= 5.4 and (d > 3.9 or (t > 0.5 and (x + y) % 2 == 0)):
                px(g, x, y)
            if 4.6 > d and abs(t - 0.5) < 0.05:
                px(g, x, y)
            # the tablet
            r = math.hypot(x - 23.5, y - 24.0)
            if r <= 6.5 and (r > 5.2 or y == 24):
                px(g, x, y)
    return g


def budget():
    g = new()
    # Three bars as the app draws them, filled to different lengths (the last over, striped),
    # and the month's mark across them.
    for i, fill in enumerate((17, 9, 25)):
        y0 = 5 + i * 8
        for x in range(3, 29):
            px(g, x, y0)
            px(g, x, y0 + 5)
        for y in range(y0, y0 + 6):
            px(g, 3, y)
            px(g, 28, y)
        for y in range(y0 + 1, y0 + 5):
            for x in range(4, 4 + fill):
                if i < 2 or (x - y) % 4 != 0:
                    px(g, x, y)
    for y in range(2, 30):
        px(g, 19, y)
    return g


def workouts():
    g = new()
    # A dumbbell lying across: a bar and two plates each side.
    for y in range(32):
        for x in range(32):
            if 15 <= y <= 16 and 6 <= x <= 25:
                px(g, x, y)
            for (x0, x1, h) in ((4, 6, 7), (7, 9, 10), (22, 24, 10), (25, 27, 7)):
                if x0 <= x <= x1 and abs(y - 15.5) <= h:
                    # the plates outlined, the inner ones filled
                    if h == 10 or x in (x0, x1) or abs(y - 15.5) > h - 1:
                        px(g, x, y)
    return g


def inventory():
    g = new()
    # A storage box: its lid, its body, and a label on the front.
    for y in range(32):
        for x in range(32):
            lid = 7 <= y <= 11 and 3 <= x <= 28 and (y in (7, 11) or x in (3, 28))
            body = 11 <= y <= 27 and 5 <= x <= 26 and (y == 27 or x in (5, 26))
            label = 15 <= y <= 20 and 11 <= x <= 20 and (y in (15, 20) or x in (11, 20))
            lines = y in (17, 18) and 13 <= x <= 18 and not (y == 18 and x > 16)
            if lid or body or label or lines:
                px(g, x, y)
    return g


def chat():
    g = new()
    # Two speech bubbles: a big one behind at the top left, a small one in front.
    def bubble(x0, y0, x1, y1, tail_left):
        for y in range(y0, y1 + 1):
            for x in range(x0, x1 + 1):
                edge = y in (y0, y1) or x in (x0, x1)
                corner = (x in (x0, x1)) and (y in (y0, y1))
                if edge and not corner:
                    px(g, x, y)
        # the tail under it
        for k in range(4):
            tx = x0 + 4 + k if tail_left else x1 - 4 - k
            px(g, tx, y1 + 1 + k if k < 3 else y1 + 3)
    bubble(2, 4, 20, 16, True)
    # the front bubble: its inside cleared first, then drawn
    for y in range(13, 26):
        for x in range(12, 30):
            g[y][x] = 0
    bubble(13, 14, 29, 24, False)
    for x in (18, 21, 24):
        px(g, x, 19)
        px(g, x + 1, 19)
    return g


def graph():
    g = new()
    # Axes with ticks, and a wave across them drawn two pixels thick.
    import math
    for k in range(3, 29):
        px(g, 6, k)
        px(g, k, 16)
    for t in (10, 14, 18, 22, 26):
        px(g, t, 15)
        px(g, t, 17)
    for t in (6, 10, 22, 26):
        px(g, 5, t)
        px(g, 7, t)
    prev = None
    for x in range(3, 30):
        y = int(round(16 - 10 * math.sin((x - 6) * math.pi / 11)))
        if prev is not None:
            for yy in range(min(prev, y), max(prev, y) + 1):
                px(g, x, yy)
        px(g, x, y)
        px(g, x, y + 1)
        prev = y
    return g


def outliner():
    g = new()
    # An outline: an open arrow and its line, two lines indented under it with dots, a box
    # ticked, and a folded arrow with its line below.
    def bar(x0, x1, y):
        for x in range(x0, x1 + 1):
            px(g, x, y)
            px(g, x, y + 1)
    for k in range(4):           # open arrow (pointing down) at the top
        for x in range(3 + k, 10 - k):
            px(g, x, 6 + k)
    bar(12, 28, 6)
    for (y, w) in ((13, 24), (20, 20)):
        px(g, 10, y)
        px(g, 11, y)
        px(g, 10, y + 1)
        px(g, 11, y + 1)
        bar(14, w, y)
    for k in range(4):           # folded arrow (pointing right) at the bottom
        for y in range(24 + k, 31 - k):
            px(g, 4 + k, y)
    bar(12, 26, 26)
    return g


def pixels():
    g = new()
    # A heart in big square pixels in a frame, a pencil across the corner.
    rect(g, 2, 2, 25, 25)
    art = [".##.##.", "#.###.#", "#######", "#######", ".#####.", "..###.."]
    for (j, row) in enumerate(art):
        for (i, c) in enumerate(row):
            if c == "#":
                x, y = 4 + i * 3, 4 + j * 3
                fill(g, x, y, x + 2, y + 2)
    for k in range(10):          # the pencil, from its tip at (17, 29) up to the right
        for t in range(-3, 4):
            x, y = 20 + k + (t + 1) // 2, 27 - k + t // 2
            if 0 <= x < W and 0 <= y < H:
                g[y][x] = 1 if t in (-3, 3) or k in (0, 9) else 0
    fill(g, 17, 28, 18, 29)
    px(g, 19, 28)
    px(g, 18, 27)
    px(g, 20, 29)
    return g


def melody():
    g = new()
    # Two notes joined by a beam, over a row of piano keys.
    for (cx, cy) in ((9, 15), (20, 13)):
        for y in range(cy - 3, cy + 4):
            for x in range(cx - 4, cx + 5):
                if (x - cx) ** 2 / 14.0 + (y - cy) ** 2 / 7.0 <= 1.0:
                    px(g, x, y)
    for (x, y0, y1) in ((12, 4, 15), (23, 2, 13)):
        fill(g, x, y0, x + 1, y1)
    for x in range(12, 25):
        for k in range(3):
            px(g, x, 4 - (x - 12) * 2 // 11 + k)
    rect(g, 2, 20, 29, 30)
    for x in (6, 10, 14, 18, 22, 26):
        for y in range(21, 30):
            px(g, x, y)
    for x in (6, 10, 18, 22, 26):
        fill(g, x - 1, 21, x + 1, 25)
    return g


def boardgames():
    g = new()
    # A corner of a board with a dark and two light pieces, and a die on it.
    rect(g, 2, 2, 29, 29)
    for k in (11, 20):
        vline(g, k, 2, 29)
        hline(g, 2, 29, k)
    def piece(cx, cy, dark):
        for y in range(32):
            for x in range(32):
                d = math.hypot(x - cx, y - cy)
                if d <= 2.95 and (dark or d > 2.0):
                    px(g, x, y)
    piece(6.5, 6.5, True)
    piece(15.5, 15.5, True)
    piece(24.5, 6.5, False)
    piece(6.5, 24.5, False)
    fill(g, 17, 17, 30, 30, 0)           # the die
    rect(g, 18, 18, 29, 29)
    for (x, y) in ((20, 20), (26, 20), (23, 23), (20, 26), (26, 26)):
        fill(g, x, y, x + 1, y + 1)
    return g


def numberpuzzles():
    g = new()
    # One box of a number square, three of its cells filled in.
    rect(g, 2, 2, 29, 29)
    rect(g, 3, 3, 28, 28)
    for k in (11, 20):
        vline(g, k, 2, 29)
        hline(g, 2, 29, k)
    digits = {1: "010110010010111", 2: "110001010100111", 3: "110001010001110"}
    for (d, cx, cy) in ((1, 4, 4), (2, 22, 13), (3, 13, 22)):
        for k, on in enumerate(digits[d]):
            if on == "1":
                px(g, cx + 1 + k % 3, cy + 1 + k // 3)
                px(g, cx + 2 + k % 3, cy + 1 + k // 3)
    return g


def moodsleep():
    g = new()
    # A smiling face with a crescent moon over its shoulder.
    for y in range(32):
        for x in range(32):
            d = math.hypot(x - 11.5, y - 19.5)
            if 8.4 < d <= 10.2:
                px(g, x, y)
            if math.hypot(x - 24.5, y - 7) <= 6.0 and math.hypot(x - 27.5, y - 5) > 5.0:
                px(g, x, y)
    fill(g, 7, 15, 8, 18)
    fill(g, 15, 15, 16, 18)
    for (x, y) in ((6, 21), (7, 22), (8, 23), (9, 24), (10, 24), (11, 24), (12, 24), (13, 24), (14, 24), (15, 23), (16, 22), (17, 21)):
        px(g, x, y)
        px(g, x, y + 1)
    return g


def home():
    g = new()
    # A house (roof, walls, a door) with a light bulb glowing in its window, rays round it.
    for i in range(0, 15):
        px(g, 15 - i, 2 + i)
        px(g, 16 + i, 2 + i)
        px(g, 15 - i, 3 + i)
        px(g, 16 + i, 3 + i)
    vline(g, 4, 14, 30)
    vline(g, 27, 14, 30)
    hline(g, 4, 27, 30)
    hline(g, 4, 27, 31)
    # the door
    vline(g, 7, 21, 29)
    vline(g, 12, 21, 29)
    hline(g, 7, 12, 21)
    px(g, 11, 25)
    # the bulb in the window
    for y in range(32):
        for x in range(32):
            d = math.hypot(x - 20.5, y - 17.5)
            if 2.6 <= d <= 3.7:
                px(g, x, y)
    hline(g, 19, 22, 22)
    hline(g, 19, 22, 24)
    hline(g, 20, 21, 25)
    for a in range(8):
        ang = a * math.pi / 4
        for r in (5.5, 6.5):
            px(g, round(20.5 + r * math.cos(ang)), round(17.5 + r * math.sin(ang)))
    return g


def readlater():
    g = new()
    # An open book seen from above, lines of text on both pages, a bookmark ribbon
    # hanging from its top into the right page.
    for x in range(2, 30):
        d = min(abs(x - 15), abs(x - 16))  # 0 at the spine
        sag = 2 if d == 0 else 1 if d < 5 else 0  # the pages dip toward the spine
        px(g, x, 6 + sag)
        px(g, x, 26 + sag)
    vline(g, 2, 6, 26)
    vline(g, 29, 6, 26)
    vline(g, 15, 8, 28)
    vline(g, 16, 8, 28)
    # the text
    for y in range(11, 24, 3):
        hline(g, 5, 12, y)
        if y < 20:
            hline(g, 19, 21, y)
        else:
            hline(g, 19, 26, y)
    # the ribbon, cut in a V at its end, clear of the text under it
    for y in range(3, 18):
        hline(g, 23, 26, y)
    g[17][24] = g[17][25] = 0  # the V
    g[16][24] = g[16][25] = 0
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
write(os.path.join(apps, "passwords.pda", "icon.pbm"), passwords(), "Passwords")
write(os.path.join(apps, "journal.pda", "icon.pbm"), journal(), "Journal")
write(os.path.join(apps, "flashcards.pda", "icon.pbm"), flashcards(), "Flashcards")
write(os.path.join(apps, "sky.pda", "icon.pbm"), sky(), "Sky")
write(os.path.join(apps, "cards.pda", "icon.pbm"), cards(), "Cards")
write(os.path.join(apps, "tens.pda", "icon.pbm"), tens(), "Tens")
write(os.path.join(apps, "browser.pda", "icon.pbm"), browser(), "Browser")
write(os.path.join(apps, "feeds.pda", "icon.pbm"), feeds(), "Feeds")
write(os.path.join(apps, "davsync.pda", "icon.pbm"), davsync(), "DAV Sync")
write(os.path.join(apps, "maps.pda", "icon.pbm"), maps(), "Maps")
write(os.path.join(apps, "dictionary.pda", "icon.pbm"), dictionary(), "Dictionary")
write(os.path.join(apps, "habits.pda", "icon.pbm"), habits(), "Habits")
write(os.path.join(apps, "sheets.pda", "icon.pbm"), sheets(), "Sheets")
write(os.path.join(apps, "recipes.pda", "icon.pbm"), recipes(), "Recipes")
write(os.path.join(apps, "chess.pda", "icon.pbm"), chess(), "Chess")
write(os.path.join(apps, "mines.pda", "icon.pbm"), mines(), "Mines")
write(os.path.join(apps, "mancala.pda", "icon.pbm"), mancala(), "Mancala")
write(os.path.join(apps, "bible.pda", "icon.pbm"), bible(), "Bible")
write(os.path.join(apps, "trips.pda", "icon.pbm"), trips(), "Trips")
write(os.path.join(apps, "crossword.pda", "icon.pbm"), crossword(), "Crossword")
write(os.path.join(apps, "timesheet.pda", "icon.pbm"), timesheet(), "Time Sheet")
write(os.path.join(apps, "metronome.pda", "icon.pbm"), metronome(), "Metronome")
write(os.path.join(apps, "tuner.pda", "icon.pbm"), tuner(), "Tuner")
write(os.path.join(apps, "transit.pda", "icon.pbm"), transit(), "Transit")
write(os.path.join(apps, "authenticator.pda", "icon.pbm"), authenticator(), "Authenticator")
write(os.path.join(apps, "wiki.pda", "icon.pbm"), wiki(), "Wiki")
write(os.path.join(apps, "tides.pda", "icon.pbm"), tides(), "Tides")
write(os.path.join(apps, "medicines.pda", "icon.pbm"), medicines(), "Medicines")
write(os.path.join(apps, "budget.pda", "icon.pbm"), budget(), "Budget")
write(os.path.join(apps, "workouts.pda", "icon.pbm"), workouts(), "Workouts")
write(os.path.join(apps, "inventory.pda", "icon.pbm"), inventory(), "Inventory")
write(os.path.join(apps, "chat.pda", "icon.pbm"), chat(), "Chat")
write(os.path.join(apps, "graph.pda", "icon.pbm"), graph(), "Graph")
write(os.path.join(apps, "outliner.pda", "icon.pbm"), outliner(), "Outliner")
write(os.path.join(apps, "pixels.pda", "icon.pbm"), pixels(), "Pixels")
write(os.path.join(apps, "melody.pda", "icon.pbm"), melody(), "Melody")
write(os.path.join(apps, "boardgames.pda", "icon.pbm"), boardgames(), "Board Games")
write(os.path.join(apps, "numberpuzzles.pda", "icon.pbm"), numberpuzzles(), "Number Puzzles")
write(os.path.join(apps, "moodsleep.pda", "icon.pbm"), moodsleep(), "Mood and Sleep")
write(os.path.join(apps, "home.pda", "icon.pbm"), home(), "Home")
write(os.path.join(apps, "readlater.pda", "icon.pbm"), readlater(), "Read Later")
print("mkicons: today, powerlog, passwords, journal, flashcards, sky, cards, tens, browser, feeds, davsync, maps, dictionary, habits, sheets, recipes, chess, mines, mancala, bible, trips, crossword, timesheet, metronome, tuner, transit, authenticator, wiki, tides, medicines, budget, workouts, inventory, chat, graph, outliner, pixels, melody, boardgames, numberpuzzles, moodsleep, home, readlater")
