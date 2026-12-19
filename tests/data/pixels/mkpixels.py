#!/usr/bin/env python3
"""Makes the Pixels app's test pictures beside itself: python3 mkpixels.py

Rocket.png: our own drawing in Pixels' inks, as another program would save it (RGBA, compressed).
Sunset.png: colours that are not inks, so Pixels edits a copy.
Island.png: 64 x 48. Wide_map.png: too big to edit.
"""
import os
import struct
import zlib

HERE = os.path.dirname(os.path.abspath(__file__))


def chunk(kind, data):
    return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))


def save(name, rows, title=None):
    h, w = len(rows), len(rows[0])
    raw = b"".join(b"\0" + b"".join(bytes(p) for p in r) for r in rows)
    out = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 6, 0, 0, 0))
    if title:
        out += chunk(b"tEXt", b"Title\0" + title.encode("latin-1"))
    out += chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b"")
    with open(os.path.join(HERE, name), "wb") as f:
        f.write(out)


INKS = {".": (0, 0, 0, 0), "k": (0, 0, 0, 255), "d": (85, 85, 85, 255), "g": (128, 128, 128, 255),
        "l": (170, 170, 170, 255), "w": (255, 255, 255, 255), "r": (255, 0, 0, 255),
        "o": (255, 128, 0, 255), "y": (255, 255, 0, 255), "G": (0, 255, 0, 255),
        "D": (0, 128, 0, 255), "c": (0, 255, 255, 255), "b": (0, 0, 255, 255)}

ROCKET = [
    ".......kk.......",
    "......krrk......",
    "......krrk......",
    ".....krrrrk.....",
    ".....kwwwwk.....",
    ".....kwkkwk.....",
    ".....kkcckk.....",
    ".....kkcckk.....",
    ".....kwkkwk.....",
    "....kkwwwwkk....",
    "...krkwwwwkrk...",
    "..krrkllllkrrk..",
    "..krkkllllkkrk..",
    "..kk..koyk..kk..",
    "......oyyo......",
    ".......oo.......",
]


def island(x, y):
    if (x - 50) ** 2 + (y - 9) ** 2 <= 25:
        return "y"
    trunk = 30 + (34 - y) // 7
    if 14 <= y <= 34 and trunk <= x <= trunk + 2:
        return "k"
    if abs(x - 33) + 2 * abs(y - 13 - abs(x - 33) // 4) < 14:
        return "D"
    if (x - 31) ** 2 / 400 + (y - 38) ** 2 / 25 <= 1:
        return "l"
    if y >= 38:
        return "b" if (x + 2 * y) % 9 else "c"
    return "."


save("Rocket.png", [[INKS[c] for c in r] for r in ROCKET], "Rocket to the Moon")
save("Sunset.png", [[(250 - 4 * y, 60 + 5 * x, 40 + 6 * y, 255) for x in range(24)] for y in range(24)])
save("Island.png", [[INKS[island(x, y)] for x in range(64)] for y in range(48)], "Île")
save("Wide_map.png", [[(x, y, 0, 255) for x in range(100)] for y in range(20)])
