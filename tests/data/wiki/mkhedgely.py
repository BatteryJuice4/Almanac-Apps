#!/usr/bin/env python3
"""Writes small ZIM files (the format Kiwix uses for offline wikis) about Hedgely, the
made-up town of the Maps tests, for the Wiki app's tests and crates/zim's:

  device/hedgely.zim      zstd clusters, the new namespaces (C, M, W; libzim 7 and later)
  device/hedgely_old.zim  xz clusters, the old namespaces (A, I, M; files made before 2021)
  hedgely-plain.zim       clusters not compressed, offsets of 64 bits, the new namespaces

The format: https://wiki.openzim.org/wiki/ZIM_file_format. Real wikis come from Kiwix's
library; this only makes test files. Needs Python 3.14 (compression.zstd)."""
import hashlib
import lzma
import os
import struct
from compression import zstd

HERE = os.path.dirname(os.path.abspath(__file__))

STYLE = "body { font-family: serif } .infobox { float: right }"
def church_png():
    """A small grey picture of a church (a real PNG: 8-bit grey, 64 x 48)."""
    import zlib
    w, h = 64, 48
    rows = []
    for y in range(h):
        row = []
        for x in range(w):
            v = 235  # sky
            if y >= 40:
                v = 120  # grass
            elif 18 <= x <= 46 and 24 <= y < 40:
                v = 60  # the nave
            elif 8 <= x <= 18 and 10 <= y < 40:
                v = 40  # the tower
            elif 8 <= x <= 18 and 2 <= y < 10 and abs(x - 13) <= (y - 2) * 5 // 8:
                v = 40  # its spire
            if 28 <= x <= 33 and 30 <= y < 40:
                v = 200  # the door
            row.append(v)
        rows.append(b"\0" + bytes(row))
    def chunk(t, d):
        return struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d) & 0xFFFFFFFF)
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 0, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(b"".join(rows), 9)) + chunk(b"IEND", b""))


PNG = church_png()


def page(title, body, old):
    css = "../-/style.css" if old else "style.css"
    return (f"<!DOCTYPE html><html><head><meta charset=\"utf-8\"><title>{title}</title>"
            f"<link rel=\"stylesheet\" href=\"{css}\"></head><body>"
            f"<h1>{title}</h1>{body}</body></html>")


def articles(old):
    img = "../I/church.png" if old else "church.png"
    long_history = "".join(
        f"<p>In {1600 + 20 * i} the town {w}.</p>"
        for i, w in enumerate([
            "built its first bridge", "held a fair on the green", "lost its mill to a flood",
            "rebuilt the mill", "opened a school", "saw its first railway",
            "lit its streets with gas", "planted the avenue of limes"]))
    return [
        ("Main_Page", "Hedgely Wiki", "<p>Welcome to the <b>Hedgely Wiki</b>, all about a small "
         "town and its places.</p><ul><li><a href=\"Hedgely\">Hedgely</a></li>"
         "<li><a href=\"High_Street\">High Street</a></li>"
         "<li><a href=\"Mill_Pond\">Mill Pond</a></li>"
         "<li><a href=\"Caf%C3%A9_Rose\">Café Rose</a></li></ul>"),
        ("Hedgely", "Hedgely", f"<p><img src=\"{img}\" alt=\"St Anne's church\"><b>Hedgely</b> is a "
         "small market town by the <a href=\"Mill_Pond\">Mill Pond</a>. Its main road is the "
         "<a href=\"High_Street#Shops\">High Street</a>.</p><h2>History</h2>" + long_history +
         "<h2>See also</h2><ul><li><a href=\"St_Anne%27s_Church\">St Anne's Church</a></li>"
         "<li><a href=\"https://example.org/hedgely\">Hedgely on the web</a></li></ul>"),
        ("High_Street", "High Street", "<p>The <b>High Street</b> runs east from the green.</p>"
         "<h2 id=\"Shops\">Shops</h2><p>A baker, a grocer and <a href=\"./Caf%C3%A9_Rose\">Café Rose</a>.</p>"),
        ("Mill_Pond", "Mill Pond", "<p>The <b>Mill Pond</b> fed the town's mill until 1890. "
         "Swans nest there each spring. Back to <a href=\"Hedgely\">Hedgely</a>.</p>"),
        ("Café_Rose", "Café Rose", "<p><b>Café Rose</b> serves tea on the "
         "<a href=\"High_Street\">High Street</a>.</p>"),
        ("St_Anne's_Church", "St Anne's Church", "<p>The church of <b>St Anne</b> was built in 1204.</p>"),
        ("Hedgerow_Lane", "Hedgerow Lane", "<p>A lane of old hedges leading to the "
         "<a href=\"Mill_Pond\">Mill Pond</a>.</p>"),
        ("Heron_Wood", "Heron Wood", "<p>A wood north of town where herons roost.</p>"),
    ]


def build(name, comp, old, listing=False):
    """listing: as libzim 7.2 and later write it, no title list in the header but the
    entry X/listing/titleOrdered/v1 (the articles' indexes by title) in a cluster not packed."""
    content = "A" if old else "C"
    files = "-" if old else "C"
    images = "I" if old else "C"
    mimes = ["text/html", "text/css", "image/png", "text/plain"]
    # (ns, url, title, mime index or None for a redirect, data or redirect url)
    ents = []
    for url, title, body in articles(old):
        ents.append((content, url, title if title != url else "", 0,
                     page(title, body, old).encode()))
    ents.append((content, "Hedgely_Town", "Hedgely Town", None, (content, "Hedgely")))
    ents.append((files, "style.css", "", 1, STYLE.encode()))
    ents.append((images, "church.png", "", 2, PNG))
    meta = {"Title": "Hedgely Wiki", "Language": "eng", "Description": "All about Hedgely",
            "Creator": "Almanac tests", "Date": "2026-12-18", "Counter": "text/html=8;image/png=1"}
    for k, v in meta.items():
        ents.append(("M", k, "", 3, v.encode()))
    if not old:
        ents.append(("W", "mainPage", "", None, (content, "Main_Page")))
    if listing:
        mimes.append("application/octet-stream+zimlisting")
        ents.append(("X", "listing/titleOrdered/v1", "", len(mimes) - 1, b""))
    ents.sort(key=lambda e: (e[0], e[1].encode()))
    index = {(e[0], e[1]): i for i, e in enumerate(ents)}
    titles = sorted(range(len(ents)), key=lambda i: (ents[i][0], (ents[i][2] or ents[i][1]).encode()))
    if listing:
        arts = [i for i in titles if ents[i][0] == content and ents[i][3] == 0]
        k = index[("X", "listing/titleOrdered/v1")]
        e = ents[k]
        ents[k] = (e[0], e[1], e[2], e[3], b"".join(struct.pack("<I", i) for i in arts))

    # blobs into clusters: text in one (compressed), the picture in another
    clusters = [[], []]
    where = {}
    for i, e in enumerate(ents):
        if e[3] is None:
            continue
        c = 1 if mimes[e[3]] in ("image/png", "application/octet-stream+zimlisting") else 0
        where[i] = (c, len(clusters[c]))
        clusters[c].append(e[4])

    def dirent(i, e):
        ns, url, title, mime, data = e
        if mime is None:
            head = struct.pack("<HBcI", 0xFFFF, 0, ns.encode(), 0) + struct.pack("<I", index[data])
        else:
            c, b = where[i]
            head = struct.pack("<HBcI", mime, 0, ns.encode(), 0) + struct.pack("<II", c, b)
        return head + url.encode() + b"\0" + title.encode() + b"\0"

    ext = comp == "none"  # the plain file uses 64-bit offsets (the "extended" bit)

    def cluster(blobs, kind):
        w = 8 if ext else 4
        offs, at = [], w * (len(blobs) + 1)
        for b in blobs:
            offs.append(at)
            at += len(b)
        offs.append(at)
        raw = b"".join(struct.pack("<Q" if ext else "<I", o) for o in offs) + b"".join(blobs)
        info = {"none": 1, "xz": 4, "zstd": 5}[kind] | (0x10 if ext else 0)
        if kind == "xz":
            raw = lzma.compress(raw, format=lzma.FORMAT_XZ, check=lzma.CHECK_CRC32)
        elif kind == "zstd":
            raw = zstd.compress(raw, level=19)
        return bytes([info]) + raw

    mime_bytes = b"".join(m.encode() + b"\0" for m in mimes) + b"\0"
    n = len(ents)
    mime_pos = 80
    url_pos = mime_pos + len(mime_bytes)
    title_pos = url_pos + 8 * n
    dir_pos = title_pos + 4 * n
    dirents = [dirent(i, e) for i, e in enumerate(ents)]
    offs, at = [], dir_pos
    for d in dirents:
        offs.append(at)
        at += len(d)
    cl_ptr_pos = at
    cl_data = [cluster(clusters[0], comp), cluster(clusters[1], "none")]
    at = cl_ptr_pos + 8 * len(cl_data)
    cl_offs = []
    for c in cl_data:
        cl_offs.append(at)
        at += len(c)
    checksum_pos = at
    main = index[(content, "Main_Page")]
    major, minor = (5, 0) if old else (6, 1)
    head = struct.pack("<IHH16sIIQQQQIIQ", 72173914, major, minor, hashlib.md5(name.encode()).digest(),
                       n, len(cl_data), url_pos, 0xFFFFFFFFFFFFFFFF if listing else title_pos, cl_ptr_pos, mime_pos, main, 0xFFFFFFFF,
                       checksum_pos)
    body = (head + mime_bytes + b"".join(struct.pack("<Q", o) for o in offs)
            + b"".join(struct.pack("<I", t) for t in titles) + b"".join(dirents)
            + b"".join(struct.pack("<Q", o) for o in cl_offs) + b"".join(cl_data))
    assert len(body) == checksum_pos
    with open(os.path.join(HERE, name), "wb") as f:
        f.write(body + hashlib.md5(body).digest())


build("device/hedgely.zim", "zstd", False, listing=True)
build("device/hedgely_old.zim", "xz", True)
build("hedgely-plain.zim", "none", False)


def words(n):
    """The same made-up text as crates/zim's tests make (a simple LCG choosing words)."""
    vocab = ["hedge", "mill", "pond", "lane", "green", "swan", "church", "market", "street",
             "the", "a", "of", "and", "by", "Hedgely", "café", "wood", "heron", "1890", "\n"]
    x, out = 12345, []
    for _ in range(n):
        x = (x * 1103515245 + 12345) & 0x7FFFFFFF
        out.append(vocab[(x >> 16) % len(vocab)])
    return " ".join(out).encode()


# xz test streams for the decoder: lc/lp/pb varied, and a multi-block one
text = words(20000)
with open(os.path.join(HERE, "words.xz"), "wb") as f:
    f.write(lzma.compress(text, format=lzma.FORMAT_XZ, check=lzma.CHECK_CRC64,
                          filters=[{"id": lzma.FILTER_LZMA2, "preset": 9, "lc": 1, "lp": 2, "pb": 0}]))
# several blocks, as xz -T makes (the CLI: Python's lzma writes one block)
import subprocess
with open(os.path.join(HERE, "words2.xz"), "wb") as f:
    f.write(subprocess.run(["xz", "-c", "-6", "--block-size=30000", "--check=sha256"], input=text,
                           capture_output=True, check=True).stdout)
