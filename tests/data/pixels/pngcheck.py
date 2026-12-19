#!/usr/bin/env python3
"""pngcheck.py FILE WxH TITLE: checks a PNG file Pixels wrote with Python's own zlib (every
chunk's CRC, the zlib data's Adler-32, the size and the title), for the tests' .post files."""
import struct
import sys
import zlib

data = open(sys.argv[1], "rb").read()
assert data[:8] == b"\x89PNG\r\n\x1a\n"
p, chunks = 8, {}
while p < len(data):
    n = struct.unpack(">I", data[p:p + 4])[0]
    body = data[p + 4:p + 8 + n]
    assert struct.unpack(">I", data[p + 8 + n:p + 12 + n])[0] == zlib.crc32(body), body[:4]
    chunks[body[:4]] = body[4:]
    p += 12 + n
w, h = struct.unpack(">II", chunks[b"IHDR"][:8])
assert "%dx%d" % (w, h) == sys.argv[2], (w, h)
assert len(zlib.decompress(chunks[b"IDAT"])) == (w + 1) * h
title = chunks.get(b"tEXt", b"Title\0")[6:].decode("latin-1")
assert title == sys.argv[3], title
assert b"IEND" in chunks
