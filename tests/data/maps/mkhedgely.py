#!/usr/bin/env python3
"""Writes hedgely.osm and hedgely.osm.pbf: a made-up town for the Maps tests (the same
data in both forms, so tools/mkmap.py's two readers can be compared)."""
import struct
import zlib

LAT0, LON0 = 51.7500, -1.2500
D = 0.0010  # about 111 m north-south, 69 m east-west


def at(x, y):
    """Grid steps east and north of the town's corner."""
    return round(LAT0 + y * D, 7), round(LON0 + x * D * 1.6, 7)


nodes, ways = [], []  # (id, lat, lon, tags) / (id, [refs], tags)
nid = [0]
road_nodes = {}  # (x, y) -> id: roads share a node where they meet, so routes can turn there


def node(x, y, tags=None):
    nid[0] += 1
    lat, lon = at(x, y)
    nodes.append((nid[0], lat, lon, tags or {}))
    return nid[0]


def way(pts, tags, closed=False):
    if "highway" in tags:
        refs = [road_nodes[p] if p in road_nodes else road_nodes.setdefault(p, node(*p)) for p in pts]
    else:
        refs = [node(x, y) for x, y in pts]
    if closed:
        refs.append(refs[0])
    ways.append((len(ways) + 1, refs, tags))


way([(0, 10), (4, 10), (6, 10), (10, 11), (14, 11), (20, 10)], {"highway": "primary", "name": "High Street"})
way([(10, 0), (10, 6), (10, 11), (9, 16), (9, 20)], {"highway": "tertiary", "name": "Church Road"})
way([(10, 6), (14, 6), (16, 4)], {"highway": "residential", "name": "Mill Lane"})
way([(4, 10), (4, 14), (6, 15)], {"highway": "residential", "name": "Orchard Close"})
way([(14, 11), (15, 15), (13, 18)], {"highway": "residential", "name": "Nightingale Way"})
way([(6, 15), (9, 16)], {"highway": "footway"})
way([(0, 2), (20, 3)], {"railway": "rail", "name": "Wend Valley Line"})
way([(0, 7), (5, 7.5), (8, 7), (12, 8), (16, 7.5), (20, 8)], {"waterway": "river", "name": "River Wend"})
way([(12, 8), (11, 6.5), (13, 6.6), (14, 7.6)], {"natural": "water", "name": "Swan Pool"}, closed=True)
way([(1, 11), (3.5, 11), (3.5, 14), (1, 14)], {"leisure": "park", "name": "Hedgely Park"}, closed=True)
way([(15, 12), (20, 12), (20, 18), (16, 18)], {"landuse": "forest", "name": "Long Wood"}, closed=True)
for i, (x, y) in enumerate([(7, 10.6), (8, 10.6), (11, 11.6), (12, 11.6), (11, 9.6), (7, 9.4)]):
    way([(x, y), (x + 0.6, y), (x + 0.6, y + 0.3), (x, y + 0.3)], {"building": "yes"}, closed=True)
node(10, 10.5, {"place": "town", "name": "Hedgely"})
node(9, 19, {"place": "village", "name": "Upper Hedgely"})
node(8.4, 10.3, {"amenity": "pub", "name": "The Plough"})
node(10.4, 12.5, {"amenity": "place_of_worship", "name": "St Anne's Church"})
node(10, 2.6, {"railway": "station", "name": "Hedgely Station"})
node(3, 12, {"amenity": "cafe", "name": "Café Béa"})  # accents: folded to ASCII


def esc(s):
    return s.replace("&", "&amp;").replace('"', "&quot;").replace("<", "&lt;")


with open("hedgely.osm", "w", encoding="utf-8") as f:
    f.write('<?xml version="1.0" encoding="UTF-8"?>\n<osm version="0.6" generator="mkhedgely">\n')
    for i, lat, lon, tags in nodes:
        if tags:
            f.write(' <node id="%d" lat="%.7f" lon="%.7f">\n' % (i, lat, lon))
            for k, v in tags.items():
                f.write('  <tag k="%s" v="%s"/>\n' % (esc(k), esc(v)))
            f.write(' </node>\n')
        else:
            f.write(' <node id="%d" lat="%.7f" lon="%.7f"/>\n' % (i, lat, lon))
    for i, refs, tags in ways:
        f.write(' <way id="%d">\n' % i)
        for r in refs:
            f.write('  <nd ref="%d"/>\n' % r)
        for k, v in tags.items():
            f.write('  <tag k="%s" v="%s"/>\n' % (esc(k), esc(v)))
        f.write(' </way>\n')
    f.write('</osm>\n')


# ---- The same as PBF ----

def vint(v):
    out = bytearray()
    while True:
        b = v & 0x7F
        v >>= 7
        out.append(b | (0x80 if v else 0))
        if not v:
            return bytes(out)


def zz(v):
    return (v << 1) ^ (v >> 63)


def field(n, wt, payload):
    if wt == 0:
        return vint(n << 3) + vint(payload)
    return vint(n << 3 | 2) + vint(len(payload)) + payload


def packed(vals, signed=False):
    return b"".join(vint(zz(v) if signed else v) for v in vals)


strings = [""]


def sid(s):
    if s not in strings:
        strings.append(s)
    return strings.index(s)


ids, lats, lons, kv = [], [], [], []
pi = pla = plo = 0
for i, lat, lon, tags in nodes:
    la, lo = round(lat * 1e7), round(lon * 1e7)  # granularity 100 nanodegrees
    ids.append(i - pi); lats.append(la - pla); lons.append(lo - plo)
    pi, pla, plo = i, la, lo
    for k, v in tags.items():
        kv += [sid(k), sid(v)]
    kv.append(0)
dense = field(1, 2, packed(ids, True)) + field(8, 2, packed(lats, True)) + \
    field(9, 2, packed(lons, True)) + field(10, 2, packed(kv))
group = field(2, 2, dense)
for i, refs, tags in ways:
    deltas, p = [], 0
    for r in refs:
        deltas.append(r - p)
        p = r
    w = field(1, 0, i) + field(2, 2, packed([sid(k) for k in tags])) + \
        field(3, 2, packed([sid(v) for v in tags.values()])) + field(8, 2, packed(deltas, True))
    group += field(3, 2, w)
table = b"".join(field(1, 2, s.encode()) for s in strings)
block = field(1, 2, table) + field(2, 2, group)


def blob(kind, data):
    b = field(2, 0, len(data)) + field(3, 2, zlib.compress(data))
    head = field(1, 2, kind.encode()) + field(3, 0, len(b))
    return struct.pack(">I", len(head)) + head + b


with open("hedgely.osm.pbf", "wb") as f:
    f.write(blob("OSMHeader", field(4, 2, b"OsmSchema-V0.6") + field(4, 2, b"DenseNodes")))
    f.write(blob("OSMData", block))
print("mkhedgely: %d nodes, %d ways" % (len(nodes), len(ways)))
