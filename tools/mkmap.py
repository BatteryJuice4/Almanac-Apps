#!/usr/bin/env python3
"""Turns an OpenStreetMap extract into a map file for the Almanac's Maps app.

    python3 tools/mkmap.py town.osm.pbf town.map [--title "Hedgely"] [--bbox S,W,N,E]

Reads OpenStreetMap XML (.osm) or PBF (.osm.pbf), with only Python's standard library.
Use a city- or county-sized extract (BBBike's city extracts, or a Geofabrik region cut
down with --bbox): every node is held in memory. Map data is (c) OpenStreetMap
contributors, under the ODbL: the file records that, and the app shows it.

The file (all numbers little-endian; "ALMAP" version 3; read by crates/omap):

  Header, 128 bytes (96 in versions 1 and 2, which have no roads for routes):
    0   "ALMAP\\0" and u16 version (3; version 2 is the same without the road graph and
        its header fields, version 1 also with ASCII names and title)
    8   u32 flags (0)
    12  i32 south, west, north, east (degrees x 1e7)
    28  u32 tile count, u32 offset of the tile index
    36  u32 offset of the names, u32 their length
    44  u32 offset of the search table, u32 its entries
    52  u32 first tile x, first tile y, last tile x, last tile y
    68  28 bytes: the title (UTF-8, NUL-padded, cut between characters)
    96  u32 offset of the road directory, u32 its entries (road tiles)
    104 u32 road nodes in all
    108 u32 offset of the road shapes, u32 their length
    116 12 bytes 0
  Tile index: per tile, sorted by (y, x): u32 x, u32 y, u32 offset, u32 length, u32
    the length of its first part (the features shown below zoom 14).
  Tiles: the map is cut into zoom-14 Web Mercator tiles. A tile is a run of features,
    those with min zoom <= 13 first:
      u8 kind, u8 min zoom, u8 flags (1 named, 2 area),
      varint feature id (the same in every tile a feature crosses),
      [varint name offset], varint point count,
      points: zigzag varint dx, dy from the previous point (the first from the tile's
      corner), in "world units": Web Mercator scaled to 2^30 for the whole world (zoom
      22 pixels), so a tile is 65536 units across.
    Lines are cut at tile edges; areas go whole into every tile they touch.
  Names: NUL-terminated UTF-8 strings (NFC), as OpenStreetMap has them, up to 60
    characters.
  Search table: 16-byte entries sorted by name (case and accents ignored, as the device
    compares them: search_key below): u32 name offset, u32 x,
    u32 y, u8 kind, 3 bytes 0. A street is listed once per stretch (pieces of the same
    name within 300 m count as one).

  Road directory: per road tile, sorted by (y, x): u32 x, u32 y, u32 offset, u32 length,
    u32 the number of its first node. Nodes are numbered in this order, so a node's tile
    is found from its number.
  Road tiles: the junctions and road ends in a zoom-14 tile: varint node count; per node
    u16 x, u16 y from the tile's corner, varint edge count, and per edge (a road from it
    to the next junction): varint the other node's number, varint its shape's offset in
    the road shapes, varint metres, u8 kind (as above), u8 flags (1 cars may go this way,
    2 people on foot may, 4 the shape runs the other way), varint name offset + 1 (0
    none). A road is an edge at each end (one-way streets allow cars one way only).
  Road shapes: per road between junctions: varint point count, varint x, varint y of the
    first point, then zigzag varint dx, dy, in world units, from end to end.

Kinds: 1 motorway, 2 trunk, 3 primary, 4 secondary, 5 tertiary, 6 street, 7 service road,
8 path, 9 railway, 10 river, 11 stream, 20 water, 21 park, 22 wood, 23 building,
40 city or town, 41 village or suburb, 42 hamlet or neighbourhood, 50 place of interest.
"""
import argparse
import math
import struct
import sys
import unicodedata
import xml.etree.ElementTree as ET
import zlib

WORLD = 1 << 30
TILE_SHIFT = 16  # zoom 14
LOW_ZOOM = 13

ROADS = {
    "motorway": (1, 10), "motorway_link": (1, 12), "trunk": (2, 10), "trunk_link": (2, 12),
    "primary": (3, 11), "primary_link": (3, 13), "secondary": (4, 12),
    "secondary_link": (4, 13), "tertiary": (5, 13), "tertiary_link": (5, 14),
    "residential": (6, 14), "unclassified": (6, 14), "living_street": (6, 14),
    "road": (6, 14), "service": (7, 15), "pedestrian": (8, 15), "footway": (8, 15),
    "path": (8, 15), "cycleway": (8, 15), "bridleway": (8, 15), "steps": (8, 16),
    "track": (8, 15),
}
# Who may use a road: (cars, people on foot); access tags below change it.
FOOT_ONLY = {"pedestrian", "footway", "path", "cycleway", "bridleway", "steps", "track"}

PLACES = {"city": (40, 10), "town": (40, 11), "village": (41, 13), "suburb": (41, 13),
          "hamlet": (42, 14), "neighbourhood": (42, 15), "quarter": (42, 14)}


def clean_name(s):
    """A name as stored: NFC, no control characters, at most 60 characters."""
    s = unicodedata.normalize("NFC", s)
    s = "".join(" " if unicodedata.category(c).startswith("C") else c for c in s)
    return " ".join(s.split())[:60]


def search_key(s):
    """Lower case without accents (webtext::doc::search_key's idea): for sorting."""
    s = s.replace("ß", "ss").replace("æ", "ae").replace("Æ", "AE").replace("œ", "oe").replace("Œ", "OE")
    s = unicodedata.normalize("NFKD", s)
    return "".join(c for c in s if not unicodedata.combining(c)).lower()


def utf8_cut(s, n):
    """s encoded in at most n bytes, cut between characters."""
    b = s.encode("utf-8")[:n]
    return b.decode("utf-8", "ignore").encode("utf-8")


def project(lat, lon):
    lat = max(-85.05, min(85.05, lat))
    x = (lon + 180.0) / 360.0 * WORLD
    r = math.radians(lat)
    y = (1.0 - math.log(math.tan(r) + 1.0 / math.cos(r)) / math.pi) / 2.0 * WORLD
    return int(round(x)), int(round(y))


def meters_per_unit(y):
    lat = math.degrees(math.atan(math.sinh(math.pi * (1 - 2 * y / WORLD))))
    return 40075016.686 * math.cos(math.radians(lat)) / WORLD


# ---- Reading ------------------------------------------------------------------------------

def read_osm_xml(path):
    nodes, ways, points = {}, [], []
    for _, el in ET.iterparse(path, events=("end",)):
        if el.tag == "node":
            nid = int(el.get("id"))
            lat, lon = float(el.get("lat")), float(el.get("lon"))
            nodes[nid] = (lat, lon)
            tags = {t.get("k"): t.get("v") for t in el.findall("tag")}
            if tags:
                points.append((lat, lon, tags))
            el.clear()
        elif el.tag == "way":
            refs = [int(n.get("ref")) for n in el.findall("nd")]
            tags = {t.get("k"): t.get("v") for t in el.findall("tag")}
            ways.append((int(el.get("id")), refs, tags))
            el.clear()
        elif el.tag == "relation":
            el.clear()
    return nodes, ways, points


def varint(buf, i):
    v = shift = 0
    while True:
        b = buf[i]
        i += 1
        v |= (b & 0x7F) << shift
        if b < 0x80:
            return v, i
        shift += 7


def zz(v):
    return (v >> 1) ^ -(v & 1)


def pb_fields(buf):
    """A protocol buffer message's fields: (number, wire type, value)."""
    i, n = 0, len(buf)
    while i < n:
        key, i = varint(buf, i)
        f, wt = key >> 3, key & 7
        if wt == 0:
            v, i = varint(buf, i)
        elif wt == 1:
            v = buf[i:i + 8]
            i += 8
        elif wt == 2:
            ln, i = varint(buf, i)
            v = buf[i:i + ln]
            i += ln
        elif wt == 5:
            v = buf[i:i + 4]
            i += 4
        else:
            raise ValueError("bad protocol buffer")
        yield f, wt, v


def packed(buf, signed=False):
    out, i = [], 0
    while i < len(buf):
        v, i = varint(buf, i)
        out.append(zz(v) if signed else v)
    return out


def read_osm_pbf(path):
    nodes, ways, points = {}, [], []
    with open(path, "rb") as f:
        data = f.read()
    i = 0
    while i < len(data):
        hlen = struct.unpack(">I", data[i:i + 4])[0]
        i += 4
        htype, dsize = "", 0
        for fn, _, v in pb_fields(data[i:i + hlen]):
            if fn == 1:
                htype = bytes(v).decode()
            elif fn == 3:
                dsize = v
        i += hlen
        blob = data[i:i + dsize]
        i += dsize
        raw = None
        for fn, _, v in pb_fields(blob):
            if fn == 1:
                raw = bytes(v)
            elif fn == 3:
                raw = zlib.decompress(v)
        if htype != "OSMData" or raw is None:
            continue
        strings, groups, gran, lat_off, lon_off = [], [], 100, 0, 0
        for fn, _, v in pb_fields(raw):
            if fn == 1:
                strings = [bytes(s).decode("utf-8", "replace") for f2, _, s in pb_fields(v) if f2 == 1]
            elif fn == 2:
                groups.append(v)
            elif fn == 17:
                gran = v
            elif fn == 19:
                lat_off = v
            elif fn == 20:
                lon_off = v

        def coord(off, v):
            return 1e-9 * (off + gran * v)

        for g in groups:
            for fn, _, v in pb_fields(g):
                if fn == 2:  # dense nodes
                    ids = lats = lons = kv = []
                    for f2, _, v2 in pb_fields(v):
                        if f2 == 1:
                            ids = packed(v2, True)
                        elif f2 == 8:
                            lats = packed(v2, True)
                        elif f2 == 9:
                            lons = packed(v2, True)
                        elif f2 == 10:
                            kv = packed(v2)
                    nid = la = lo = 0
                    k = 0
                    for j in range(len(ids)):
                        nid += ids[j]
                        la += lats[j]
                        lo += lons[j]
                        lat, lon = coord(lat_off, la), coord(lon_off, lo)
                        nodes[nid] = (lat, lon)
                        tags = {}
                        while k < len(kv) and kv[k] != 0:
                            tags[strings[kv[k]]] = strings[kv[k + 1]]
                            k += 2
                        k += 1
                        if tags:
                            points.append((lat, lon, tags))
                elif fn == 1:  # plain nodes
                    nid = lat = lon = 0
                    keys, vals = [], []
                    for f2, _, v2 in pb_fields(v):
                        if f2 == 1:
                            nid = zz(v2)
                        elif f2 == 2:
                            keys = packed(v2)
                        elif f2 == 3:
                            vals = packed(v2)
                        elif f2 == 8:
                            lat = coord(lat_off, zz(v2))
                        elif f2 == 9:
                            lon = coord(lon_off, zz(v2))
                    nodes[nid] = (lat, lon)
                    if keys:
                        points.append((lat, lon, {strings[a]: strings[b] for a, b in zip(keys, vals)}))
                elif fn == 3:  # ways
                    wid, keys, vals, refs = 0, [], [], []
                    for f2, _, v2 in pb_fields(v):
                        if f2 == 1:
                            wid = v2
                        elif f2 == 2:
                            keys = packed(v2)
                        elif f2 == 3:
                            vals = packed(v2)
                        elif f2 == 8:
                            r, acc = packed(v2, True), 0
                            for d in r:
                                acc += d
                                refs.append(acc)
                    ways.append((wid, refs, {strings[a]: strings[b] for a, b in zip(keys, vals)}))
    return nodes, ways, points


# ---- What each thing is -------------------------------------------------------------------

def way_kind(tags, closed):
    """(kind, min zoom, area) or None."""
    hw = tags.get("highway")
    if hw in ROADS and tags.get("area") != "yes":
        k, z = ROADS[hw]
        return k, z, False
    if tags.get("railway") in ("rail", "light_rail", "subway", "narrow_gauge", "tram"):
        return 9, 12, False
    ww = tags.get("waterway")
    if ww in ("river", "canal"):
        return 10, 11, False
    if ww in ("stream", "ditch", "drain"):
        return 11, 14, False
    if not closed:
        return None
    if tags.get("natural") == "water" or tags.get("water") or ww == "riverbank" or \
            tags.get("landuse") in ("reservoir", "basin"):
        return 20, 0, True
    if tags.get("leisure") in ("park", "garden", "nature_reserve", "playground", "pitch",
                               "recreation_ground", "golf_course") or \
            tags.get("landuse") in ("grass", "meadow", "village_green", "recreation_ground",
                                    "cemetery", "allotments") or tags.get("amenity") == "grave_yard":
        return 21, 0, True
    if tags.get("natural") in ("wood", "scrub", "heath") or tags.get("landuse") == "forest":
        return 22, 0, True
    if tags.get("building") and tags.get("building") != "no":
        return 23, 16, True
    return None


def road_access(tags):
    """(kind, cars forwards, cars backwards, on foot) for a road, or None."""
    hw = tags.get("highway")
    if hw not in ROADS or tags.get("area") == "yes":
        return None
    car = hw not in FOOT_ONLY
    foot = hw not in ("motorway", "motorway_link")
    if tags.get("access") in ("no", "private"):
        car = foot = False
    mv = tags.get("motor_vehicle", tags.get("motorcar"))
    if mv in ("no", "private"):
        car = False
    elif mv in ("yes", "designated", "permissive", "destination"):
        car = True
    ft = tags.get("foot")
    if ft in ("no", "private"):
        foot = False
    elif ft in ("yes", "designated", "permissive"):
        foot = True
    fwd = bwd = car
    ow = tags.get("oneway")
    implied = hw == "motorway" or tags.get("junction") in ("roundabout", "circular")
    if ow in ("yes", "true", "1") or (implied and ow != "no"):
        bwd = False
    elif ow == "-1":
        fwd = False
    if not (car or foot):
        return None
    return ROADS[hw][0], fwd, bwd, foot


def road_graph(nodes, ways, inside, name_off):
    """The road directory, road tiles and road shapes (see the top), and the node count."""
    roads = []
    use = {}
    for wid, refs, tags in ways:
        acc = road_access(tags)
        refs = [r for r in refs if r in nodes]
        if not acc or len(refs) < 2 or not any(inside(*nodes[r]) for r in refs):
            continue
        nm = clean_name(tags.get("name") or tags.get("ref") or "")
        roads.append((refs, acc, nm))
        for r in refs:
            use[r] = use.get(r, 0) + 1
        use[refs[0]] += 1
        use[refs[-1]] += 1
    # a junction: where roads meet, or a road ends
    joints = {r for r, n in use.items() if n >= 2}
    xy = {r: project(*nodes[r]) for r in joints}
    order = sorted(joints, key=lambda r: (xy[r][1] >> TILE_SHIFT, xy[r][0] >> TILE_SHIFT, xy[r][1], xy[r][0]))
    number = {r: i for i, r in enumerate(order)}
    edges = {r: [] for r in joints}
    shapes = bytearray()
    for refs, (kind, fwd, bwd, foot), nm in roads:
        start = 0
        for i in range(1, len(refs)):
            if refs[i] not in joints:
                continue
            a, b = refs[start], refs[i]
            pts = [project(*nodes[r]) for r in refs[start:i + 1]]
            start = i
            if a == b and len(pts) <= 2:
                continue
            metres = 0.0
            for (x0, y0), (x1, y1) in zip(pts, pts[1:]):
                metres += math.hypot(x1 - x0, y1 - y0) * meters_per_unit((y0 + y1) / 2)
            pts = simplify(pts, 16)
            off = len(shapes)
            put_varint(shapes, len(pts))
            put_varint(shapes, pts[0][0])
            put_varint(shapes, pts[0][1])
            for (x0, y0), (x1, y1) in zip(pts, pts[1:]):
                put_zz(shapes, x1 - x0)
                put_zz(shapes, y1 - y0)
            name = name_off(nm) + 1 if nm else 0
            m = max(1, int(round(metres)))
            for frm, to, cars, rev in ((a, b, fwd, 0), (b, a, bwd, 4)):
                flags = (1 if cars else 0) | (2 if foot else 0)
                if flags:
                    edges[frm].append((number[to], off, m, kind, flags | rev, name))
    directory = []  # (tile, its bytes, its first node's number); main() lays them out
    tiles = {}
    for r in order:
        tiles.setdefault((xy[r][0] >> TILE_SHIFT, xy[r][1] >> TILE_SHIFT), []).append(r)
    tile_order = sorted(tiles, key=lambda t: (t[1], t[0]))
    for t in tile_order:
        block = bytearray()
        put_varint(block, len(tiles[t]))
        for r in tiles[t]:
            x, y = xy[r]
            block += struct.pack("<2H", x - (t[0] << TILE_SHIFT), y - (t[1] << TILE_SHIFT))
            put_varint(block, len(edges[r]))
            for to, off, m, kind, flags, name in edges[r]:
                put_varint(block, to)
                put_varint(block, off)
                put_varint(block, m)
                block += bytes((kind, flags))
                put_varint(block, name)
        directory.append((t, block, number[tiles[t][0]]))
    return directory, shapes, len(order)


def area_zoom(pts, base):
    """Min zoom of an area by its size: big areas show sooner."""
    a = 0
    for i in range(len(pts)):
        x0, y0 = pts[i - 1]
        x1, y1 = pts[i]
        a += x0 * y1 - x1 * y0
    m = meters_per_unit(pts[0][1])
    km2 = abs(a) / 2 * m * m / 1e6
    z = 10 if km2 >= 1 else 12 if km2 >= 0.1 else 13 if km2 >= 0.01 else 15
    return max(z, base)


def poi(tags):
    return any(k in tags for k in ("amenity", "shop", "tourism", "historic", "leisure", "railway")) \
        and "name" in tags


# ---- Geometry -----------------------------------------------------------------------------

def simplify(pts, tol):
    """Douglas-Peucker. A closed ring is cut in two at its farthest point first."""
    if len(pts) < 3:
        return pts
    if pts[0] == pts[-1]:
        far = max(range(len(pts)), key=lambda i: (pts[i][0] - pts[0][0]) ** 2 + (pts[i][1] - pts[0][1]) ** 2)
        if far == 0:
            return pts[:1]
        return simplify(pts[:far + 1], tol)[:-1] + simplify(pts[far:], tol)
    keep = [False] * len(pts)
    keep[0] = keep[-1] = True
    stack = [(0, len(pts) - 1)]
    while stack:
        a, b = stack.pop()
        (x0, y0), (x1, y1) = pts[a], pts[b]
        dx, dy = x1 - x0, y1 - y0
        ln = math.hypot(dx, dy) or 1
        best, bi = -1, -1
        for i in range(a + 1, b):
            x, y = pts[i]
            d = abs(dy * (x - x0) - dx * (y - y0)) / ln
            if d > best:
                best, bi = d, i
        if best > tol:
            keep[bi] = True
            stack += [(a, bi), (bi, b)]
    return [p for p, k in zip(pts, keep) if k]


def tiles_of_box(x0, y0, x1, y1):
    for ty in range(min(y0, y1) >> TILE_SHIFT, (max(y0, y1) >> TILE_SHIFT) + 1):
        for tx in range(min(x0, x1) >> TILE_SHIFT, (max(x0, x1) >> TILE_SHIFT) + 1):
            yield tx, ty


def cut_line(pts):
    """A line's pieces per tile: {tile: [[points]...]} (segments touching a tile)."""
    out = {}
    for i in range(1, len(pts)):
        a, b = pts[i - 1], pts[i]
        for t in tiles_of_box(a[0], a[1], b[0], b[1]):
            pieces = out.setdefault(t, [])
            if pieces and pieces[-1][-1] == a:
                pieces[-1].append(b)
            else:
                pieces.append([a, b])
    return out


# ---- Writing ------------------------------------------------------------------------------

def put_varint(out, v):
    while True:
        b = v & 0x7F
        v >>= 7
        if v:
            out.append(b | 0x80)
        else:
            out.append(b)
            return


def put_zz(out, v):
    put_varint(out, (v << 1) ^ (v >> 63) if v < 0 else v << 1)


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("src", help="an .osm or .osm.pbf file")
    ap.add_argument("out", help="the map file to write (copy it to PDA/maps/ on the card)")
    ap.add_argument("--title", help="the map's name (default: from the output file's name)")
    ap.add_argument("--bbox", help="only this box: south,west,north,east in degrees")
    a = ap.parse_args()

    read = read_osm_pbf if a.src.endswith(".pbf") else read_osm_xml
    nodes, ways, points = read(a.src)
    box = [float(v) for v in a.bbox.split(",")] if a.bbox else None

    def inside(lat, lon):
        return not box or (box[0] <= lat <= box[2] and box[1] <= lon <= box[3])

    names, name_at = bytearray(), {}

    def name_off(s):
        if s not in name_at:
            name_at[s] = len(names)
            names.extend(s.encode("utf-8") + b"\0")
        return name_at[s]

    feats = []  # (kind, minz, area, name, points)
    for wid, refs, tags in ways:
        coords = [nodes[r] for r in refs if r in nodes]
        if len(coords) < 2 or not any(inside(*c) for c in coords):
            continue
        closed = len(refs) > 3 and refs[0] == refs[-1]
        k = way_kind(tags, closed)
        if not k:
            continue
        kind, minz, area = k
        pts = [project(lat, lon) for lat, lon in coords]
        pts = simplify(pts, 16)
        if area and len(pts) < 4:
            continue
        if area:
            minz = area_zoom(pts, 16 if kind == 23 else max(minz, 10))
        nm = clean_name(tags["name"]) if "name" in tags and kind != 23 else ""
        feats.append((kind, minz, area, nm, pts))
    for lat, lon, tags in points:
        if not inside(lat, lon) or "name" not in tags:
            continue
        if tags.get("place") in PLACES:
            kind, minz = PLACES[tags["place"]]
        elif poi(tags):
            kind, minz = 50, 16
        else:
            continue
        feats.append((kind, minz, False, clean_name(tags["name"]), [project(lat, lon)]))
    if not feats:
        sys.exit("mkmap: nothing to map in %s" % a.src)

    tiles = {}  # tile -> (low bytes, high bytes)
    search = []
    for fid, (kind, minz, area, nm, pts) in enumerate(feats):
        if area or len(pts) == 1:
            xs, ys = [p[0] for p in pts], [p[1] for p in pts]
            parts = {t: [pts] for t in tiles_of_box(min(xs), min(ys), max(xs), max(ys))}
        else:
            parts = cut_line(pts)
        noff = name_off(nm) if nm else None
        for (tx, ty), pieces in parts.items():
            low, high = tiles.setdefault((tx, ty), (bytearray(), bytearray()))
            out = low if minz <= LOW_ZOOM else high
            for piece in pieces:
                out += bytes((kind, minz, (1 if nm else 0) | (2 if area else 0)))
                put_varint(out, fid)
                if nm:
                    put_varint(out, noff)
                put_varint(out, len(piece))
                px, py = tx << TILE_SHIFT, ty << TILE_SHIFT
                for x, y in piece:
                    put_zz(out, x - px)
                    put_zz(out, y - py)
                    px, py = x, y
        if nm:
            mid = pts[len(pts) // 2]
            search.append((nm, kind, mid))

    # a street once per stretch: pieces of one name within 300 m are one
    search.sort(key=lambda e: (search_key(e[0]), e[0], e[2]))
    kept = []
    for nm, kind, (x, y) in search:
        lim = 300 / meters_per_unit(y)
        if kept and kept[-1][0] == nm and kind < 40 and \
                math.hypot(kept[-1][2][0] - x, kept[-1][2][1] - y) < lim:
            continue
        kept.append((nm, kind, (x, y)))

    road_tiles, shapes, road_nodes = road_graph(nodes, ways, inside, name_off)

    order = sorted(tiles, key=lambda t: (t[1], t[0]))
    title = a.title or a.out.rsplit("/", 1)[-1].rsplit(".", 1)[0]
    lats = [n[0] for n in nodes.values() if inside(*n)]
    lons = [n[1] for n in nodes.values() if inside(*n)]
    bbox = box or [min(lats), min(lons), max(lats), max(lons)]

    body, index = bytearray(), bytearray()
    head_len = 128
    index_off = head_len
    data_off = index_off + 20 * len(order)
    for t in order:
        low, high = tiles[t]
        index += struct.pack("<5I", t[0], t[1], data_off + len(body), len(low) + len(high), len(low))
        body += low + high
    names_off = data_off + len(body)
    search_off = names_off + len(names)
    stab = bytearray()
    for nm, kind, (x, y) in kept:
        stab += struct.pack("<3IB3x", name_at[nm], x, y, kind)
    road_dir_off = search_off + len(stab)
    blocks_off = road_dir_off + 20 * len(road_tiles)
    road_dir, blocks = bytearray(), bytearray()
    for (tx, ty), block, first in road_tiles:
        road_dir += struct.pack("<5I", tx, ty, blocks_off + len(blocks), len(block), first)
        blocks += block
    shapes_off = blocks_off + len(blocks)
    txs, tys = [t[0] for t in order], [t[1] for t in order]
    head = struct.pack("<6sHI4i2I2I2I4I", b"ALMAP\0", 3, 0,
                       *(int(round(v * 1e7)) for v in bbox),
                       len(order), index_off, names_off, len(names), search_off, len(kept),
                       min(txs), min(tys), max(txs), max(tys))
    head += utf8_cut(clean_name(title), 27).ljust(28, b"\0")
    head += struct.pack("<5I12x", road_dir_off, len(road_tiles), road_nodes, shapes_off, len(shapes))
    assert len(head) == head_len
    data = head + index + body + names + stab + road_dir + blocks + shapes
    with open(a.out, "wb") as f:
        f.write(data)
    print("mkmap: %s: %d features, %d tiles, %d names in the search, %d road junctions, %d KB" % (
        a.out, len(feats), len(order), len(kept), road_nodes, len(data) // 1024))


if __name__ == "__main__":
    main()
