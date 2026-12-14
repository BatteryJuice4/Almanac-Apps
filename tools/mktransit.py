#!/usr/bin/env python3
"""Turns a transit agency's GTFS feed (the zip file they publish) into a timetable file for
the Almanac's Transit app.

    python3 tools/mktransit.py gtfs.zip mytown.transit [--title "My Town"]
        [--from 2026-12-13] [--to 2027-03-01] [--bbox south,west,north,east]
        [--agency NAME] [--lines 1,2,Red] [--credit TEXT]

Feeds are listed at https://mobilitydatabase.org and on the agencies' own sites; each has its
own terms. Only Python's standard library is used. Copy the result to the card's
PDA/appdata/transit/. Timetables end: make a new file when the agency publishes a new feed.

What is kept: every run of every line on every day from --from (today, or the feed's first day
if that is later) to --to (the feed's last day, at most 400 days), in whole minutes. Stops of
one name within 300 m of each other (the two sides of a road, the platforms of a station) are
one *place*. Places within 400 m are joined by a walk.

The file (all numbers little-endian; varint: 7 bits a byte, low first; string: varint length +
UTF-8; "ALTRN" version 1; read by crates/timetable):

  Header, 128 bytes:
    0   "ALTRN\\0" and u16 version (1)
    8   i32 the first day, i32 the last (days since 1970-01-01)
    16  u32 places, u32 patterns, u32 runs, u32 lines, u32 services
    36  nine sections, each u32 offset, u32 length: lines, services, word index, words, places,
        place details, pattern table, patterns, credit; then 20 bytes 0
  Lines: per line: string its short name, string its long name, u8 its kind (GTFS's
    route_type: 0 tram, 1 metro, 2 train, 3 bus, 4 ferry, 5 cable tram, 6 cable car,
    7 funicular, 11 trolleybus, 12 monorail).
  Services: per service: a bit for each day, the first day in the lowest bit.
  Words: every word of every place's name: u8 length, the word as a key (mkdict.py's key_of),
    varint the place; in order of the word, then the place.
  Word index: per 64 words: u32 offset (from the words' start), u8 length, the first word.
  Places, 12 bytes each, in order of name: i32 latitude, i32 longitude (millionths of a
    degree), u32 offset of its details (from the details' start).
  Place details: string name; u8 minutes to change there; varint count of the lines that call
    there: varint each, in order; varint count of the patterns that call there: varint the pattern (less the one before), varint which of its stops; varint
    count of walks, nearest first: varint the place, varint minutes.
  Pattern table: u32 offset of each pattern (from the patterns' start), and the end.
  Patterns: runs of one line with the same stops, none overtaking another: varint line; string
    where it goes; varint count of stops: varint place * 8 + flags (1 nobody gets on, 2 nobody
    gets off, 4 a string follows: the platform); varint count of time profiles: for each stop
    but the first varint minutes from leaving the one before * 2 + 1 if it waits, then varint
    minutes it waits; varint count of runs, by the minute they start: varint that minute (less
    the one before's; after midnight goes on past 1440), varint service, varint profile (left
    out when there is only one).
  Credit: string the title, string where the data is from.
"""
import argparse
import csv
import datetime
import io
import math
import os
import re
import struct
import sys
import zipfile

sys.dont_write_bytecode = True
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from mkdict import clean_text, key_of, put_str, put_varint  # noqa: E402

SAME_PLACE_M = 300
WALK_M = 400
WALKS_MAX = 16
EPOCH = datetime.date(1970, 1, 1)
KINDS = {0, 1, 2, 3, 4, 5, 6, 7, 11, 12}


def day_of(s):
    s = s.strip().replace("-", "")
    return (datetime.date(int(s[:4]), int(s[4:6]), int(s[6:8])) - EPOCH).days


def seconds(s):
    s = s.strip()
    if not s:
        return None
    h, m, sec = s.split(":")
    return int(h) * 3600 + int(m) * 60 + int(sec)


def kind_of(t):
    """GTFS's route_type, the extended ones (100 and up) brought back to the basic ones."""
    t = int(t or 3)
    if t in KINDS:
        return t
    return {1: 2, 2: 3, 3: 2, 4: 1, 5: 1, 6: 1, 7: 3, 8: 11, 9: 0, 10: 4, 12: 4, 13: 6, 14: 7}.get(t // 100, 3)


def metres(a, b):
    """Between two (lat, lon), near enough for a town."""
    k = 111320.0
    dy = (a[0] - b[0]) * k
    dx = (a[1] - b[1]) * k * math.cos(math.radians((a[0] + b[0]) / 2))
    return math.hypot(dx, dy)


def natural(s):
    return [(0, int(p), "") if p.isdigit() else (1, 0, p) for p in re.findall(r"\d+|\D+", s.lower())]


class Feed:
    def __init__(self, path):
        self.zip = zipfile.ZipFile(path) if os.path.isfile(path) else None
        self.dir = path
        if self.zip:  # some feeds keep the files in a folder
            self.names = {os.path.basename(n): n for n in self.zip.namelist()}

    def rows(self, name):
        if self.zip:
            if name not in self.names:
                return
            f = self.zip.open(self.names[name])
        else:
            p = os.path.join(self.dir, name)
            if not os.path.exists(p):
                return
            f = open(p, "rb")
        with f:
            r = csv.reader(io.TextIOWrapper(f, encoding="utf-8-sig", newline=""))
            head = [h.strip() for h in next(r, [])]
            for row in r:
                if row:
                    yield dict(zip(head, row))


class Near:
    """Finds what is within a distance: a grid of about 450 m squares."""

    def __init__(self):
        self.cells = {}

    @staticmethod
    def cell(p):
        return int(p[0] // 0.004), int(p[1] * max(math.cos(math.radians(p[0])), 0.05) // 0.004)

    def add(self, p, what):
        self.cells.setdefault(self.cell(p), []).append((p, what))

    def around(self, p, dist):
        y, x = self.cell(p)
        out = []
        for j in (-1, 0, 1):
            for i in (-2, -1, 0, 1, 2):  # the squares' edges move a little with the latitude
                for q, what in self.cells.get((y + j, x + i), ()):
                    d = metres(p, q)
                    if d <= dist:
                        out.append((d, what))
        out.sort()
        return out


def read_services(feed, first, last):
    """{service id: bitmap of the days from first}, only those that run at all."""
    out = {}
    days = last - first + 1
    names = ["monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday"]
    for r in feed.rows("calendar.txt"):
        runs = [r.get(n, "0").strip() == "1" for n in names]
        a, b = max(day_of(r["start_date"]), first), min(day_of(r["end_date"]), last)
        bits = 0
        for d in range(a, b + 1):
            if runs[(d + 3) % 7]:  # 1970-01-01 was a Thursday
                bits |= 1 << (d - first)
        out[r["service_id"]] = bits
    for r in feed.rows("calendar_dates.txt"):
        d = day_of(r["date"]) - first
        if 0 <= d < days:
            bits = out.get(r["service_id"], 0)
            out[r["service_id"]] = bits | 1 << d if r["exception_type"].strip() == "1" else bits & ~(1 << d)
    return {k: v for k, v in out.items() if v}


def feed_days(feed):
    a, b = [], []
    for r in feed.rows("calendar.txt"):
        a.append(day_of(r["start_date"]))
        b.append(day_of(r["end_date"]))
    for r in feed.rows("calendar_dates.txt"):
        if r["exception_type"].strip() == "1":
            a.append(day_of(r["date"]))
            b.append(day_of(r["date"]))
    if not a:
        sys.exit("mktransit: the feed has no days (calendar.txt, calendar_dates.txt)")
    return min(a), max(b)


def fill_times(calls):
    """Whole minutes [(arrive, leave)] of a run's calls [(arr, dep) in seconds or None]; the times
    the feed leaves out are spread evenly between those it gives."""
    n = len(calls)
    t = [[a if a is not None else d, d if d is not None else a] for a, d in calls]
    known = [i for i in range(n) if t[i][0] is not None]
    if len(known) < 2 or known[0] != 0 or known[-1] != n - 1:
        return None
    for a, b in zip(known, known[1:]):
        for i in range(a + 1, b):
            s = t[a][1] + (t[b][0] - t[a][1]) * (i - a) // (b - a)
            t[i] = [s, s]
    out, last = [], 0
    for a, d in t:
        a = max(a // 60, last)
        d = max(d // 60, a)
        out.append((a, d))
        last = d
    return out


def build(args):
    feed = Feed(args.feed)
    f0, f1 = feed_days(feed)
    first = day_of(args.first) if args.first else max(f0, (datetime.date.today() - EPOCH).days)
    last = min(day_of(args.last) if args.last else f1, first + 399)
    if last < first:
        sys.exit("mktransit: this feed ended on %s: download a newer one" % (EPOCH + datetime.timedelta(f1)))
    services = read_services(feed, first, last)

    # ---- Lines and runs ----
    agencies = {r.get("agency_id", ""): clean_text(r.get("agency_name", "")) for r in feed.rows("agency.txt")}
    want = {s.strip().lower() for s in args.lines.split(",")} if args.lines else None
    lines, line_of = [], {}
    for r in feed.rows("routes.txt"):
        short, long = clean_text(r.get("route_short_name")), clean_text(r.get("route_long_name"))
        if want and short.lower() not in want and long.lower() not in want:
            continue
        if args.agency and args.agency.lower() not in agencies.get(r.get("agency_id", ""), "").lower():
            continue
        if not short:
            short, long = long, ""
        key = (short, "" if long == short else long, kind_of(r.get("route_type")))
        if key not in lines:
            lines.append(key)
        line_of[r["route_id"]] = key
    runs = {}  # trip id: [line, service, headsign]
    for r in feed.rows("trips.txt"):
        if r["route_id"] in line_of and r["service_id"] in services:
            runs[r["trip_id"]] = (line_of[r["route_id"]], r["service_id"], clean_text(r.get("trip_headsign")))

    # ---- Stops into places ----
    stops = {}
    for r in feed.rows("stops.txt"):
        stops[r["stop_id"]] = r
    box = [float(v) for v in args.bbox.split(",")] if args.bbox else None
    where, station = {}, {}
    for sid, r in stops.items():
        up = stops.get(r.get("parent_station") or "", r)
        if up.get("parent_station") in stops:  # a boarding area's platform's station
            up = stops[up["parent_station"]]
        at = r if (r.get("stop_lat") or "").strip() else up
        try:
            p = (float(at["stop_lat"]), float(at["stop_lon"]))
        except (ValueError, KeyError):
            continue
        if box and not (box[0] <= p[0] <= box[2] and box[1] <= p[1] <= box[3]):
            continue
        where[sid] = p
        station[sid] = up["stop_id"]

    calls = {}  # trip id: [(sequence, stop, arr, dep, pickup, drop off)]
    used = set()
    for r in feed.rows("stop_times.txt"):
        t, s = r["trip_id"], r.get("stop_id", "")
        if t in runs and s in where:
            calls.setdefault(t, []).append((int(r["stop_sequence"]), s, seconds(r.get("arrival_time", "")),
                                            seconds(r.get("departure_time", "")),
                                            (r.get("pickup_type") or "0").strip() == "1",
                                            (r.get("drop_off_type") or "0").strip() == "1"))
            used.add(s)

    names, groups = {}, {}  # a station's stops together, then those of one name near each other
    for s in sorted(used):
        groups.setdefault(station[s], []).append(s)
    by_name = {}
    for st, ss in groups.items():
        name = clean_text(stops[st].get("stop_name")) or clean_text(stops[ss[0]].get("stop_name")) or "Stop " + st
        p = (sum(where[s][0] for s in ss) / len(ss), sum(where[s][1] for s in ss) / len(ss))
        by_name.setdefault(key_of(name), []).append((name, p, ss))
    places = []  # [name, (lat, lon), [stops]]
    for same in by_name.values():
        mine = []
        for name, p, ss in same:
            for q in mine:
                if metres(q[1], p) <= SAME_PLACE_M:
                    n, m = len(q[2]), len(ss)
                    q[1] = ((q[1][0] * n + p[0] * m) / (n + m), (q[1][1] * n + p[1] * m) / (n + m))
                    q[2] += ss
                    break
            else:
                mine.append([name, p, list(ss)])
        places += mine
    places.sort(key=lambda q: (key_of(q[0]), q[1]))
    place_of = {s: i for i, q in enumerate(places) for s in q[2]}

    # ---- Runs into patterns ----
    often = {}
    for r in feed.rows("frequencies.txt"):
        if r["trip_id"] in calls:
            often.setdefault(r["trip_id"], []).append((seconds(r["start_time"]), seconds(r["end_time"]), int(r["headway_secs"])))
    service_no, service_bits = {}, []
    sets = {}  # (line, headsign, stops): [(start, service, profile)]
    skipped = 0
    for t, cs in calls.items():
        cs.sort()
        times = fill_times([(c[2], c[3]) for c in cs])
        if not times:
            skipped += 1
            continue
        line, service, head = runs[t]
        seq, out = [], []  # calls at one place in a row are one
        for c, tm in zip(cs, times):
            p = place_of[c[1]]
            platform = clean_text(stops[c[1]].get("platform_code"))
            if seq and seq[-1][0] == p:
                seq[-1] = (p, seq[-1][1] and c[4], seq[-1][2] and c[5], seq[-1][3])
                out[-1] = (out[-1][0], tm[1])
            else:
                seq.append((p, c[4], c[5], platform))
                out.append(tm)
        if len(seq) < 2:
            continue
        bits = services[service]
        if bits not in service_no:
            service_no[bits] = len(service_bits)
            service_bits.append(bits)
        start = out[0][1]
        prof = tuple((b[0] - a[1], b[1] - b[0]) for a, b in zip(out, out[1:-1] + [(out[-1][0],) * 2]))
        starts = [start]
        if t in often:
            starts = [s // 60 for a, b, h in often[t] for s in range(a, b, max(h, 30))]
        key = (line, head or places[seq[-1][0]][0], tuple(seq))
        sets.setdefault(key, []).extend((s, service_no[bits], prof) for s in starts)

    patterns = []
    for (line, head, seq), rs in sets.items():
        rs.sort()
        parts = []  # no run in a part overtakes another
        for start, service, prof in sorted(set(rs)):
            tl, at = [start], start
            for run, wait in prof:
                tl += [at + run, at + run + wait]
                at += run + wait
            for part in parts:
                if all(a <= b for a, b in zip(part[0], tl)):
                    part[0] = tl
                    part[1].append((start, service, prof))
                    break
            else:
                parts.append([tl, [(start, service, prof)]])
        patterns += [(line, head, seq, p[1]) for p in parts]
    if not patterns:
        sys.exit("mktransit: nothing runs on those days")
    lines.sort(key=lambda k: (natural(k[0]), k))
    line_no = {k: i for i, k in enumerate(lines)}
    patterns.sort(key=lambda p: (line_no[p[0]], p[1], p[2], p[3][0][0]))

    # ---- Walks and changing ----
    near = Near()
    for i, q in enumerate(places):
        near.add(q[1], i)
    walks = [{} for _ in places]
    for i, q in enumerate(places):
        for d, j in near.around(q[1], WALK_M):
            if i != j:
                walks[i][j] = 1 + math.ceil(d * 1.25 / 75)  # streets aren't straight; 75 m a minute
    kinds = [set() for _ in places]
    calls_at = [[] for _ in places]
    for n, (line, _, seq, _) in enumerate(patterns):
        for k, st in enumerate(seq):
            calls_at[st[0]].append((n, k))
            kinds[st[0]].add(line)
    change = [4 if len(k) > 1 and any(x[2] in (1, 2) for x in k) else 2 for k in kinds]
    told = {}
    for r in feed.rows("transfers.txt"):
        a, b = place_of.get(r.get("from_stop_id", "")), place_of.get(r.get("to_stop_id", ""))
        if a is None or b is None:
            continue
        kind, secs = (r.get("transfer_type") or "0").strip(), r.get("min_transfer_time") or ""
        if a == b:
            if kind == "2" and secs:
                told[a] = max(told.get(a, 0), math.ceil(int(secs) / 60))
        elif kind == "3":
            walks[a].pop(b, None)
        elif kind == "2" and secs:
            walks[a][b] = math.ceil(int(secs) / 60)
        elif b not in walks[a] and metres(places[a][1], places[b][1]) < 1500:
            walks[a][b] = 1 + math.ceil(metres(places[a][1], places[b][1]) * 1.25 / 75)
    for a, m in told.items():
        change[a] = min(m, 60)

    # ---- Writing ----
    out_lines = bytearray()
    for short, long, kind in lines:
        put_str(out_lines, short)
        put_str(out_lines, long)
        out_lines.append(kind)
    width = (last - first + 8) // 8
    out_services = b"".join(b.to_bytes(width, "little") for b in service_bits)
    words = sorted({(w.encode()[:255], i) for i, q in enumerate(places)
                    for w in re.split(r"[^\w]|_", key_of(q[0])) if w})
    out_words, out_index = bytearray(), bytearray()
    for n, (w, i) in enumerate(words):
        if n % 64 == 0:
            out_index += struct.pack("<IB", len(out_words), len(w)) + w
        out_words.append(len(w))
        out_words += w
        put_varint(out_words, i)
    out_places, out_details = bytearray(), bytearray()
    for i, q in enumerate(places):
        out_places += struct.pack("<iiI", round(q[1][0] * 1e6), round(q[1][1] * 1e6), len(out_details))
        put_str(out_details, q[0])
        out_details.append(change[i])
        here = sorted({line_no[k] for k in kinds[i]})
        put_varint(out_details, len(here))
        for k in here:
            put_varint(out_details, k)
        put_varint(out_details, len(calls_at[i]))
        prev = 0
        for n, k in calls_at[i]:
            put_varint(out_details, n - prev)
            put_varint(out_details, k)
            prev = n
        ws = sorted(walks[i].items(), key=lambda w: (w[1], w[0]))[:WALKS_MAX]
        put_varint(out_details, len(ws))
        for j, m in ws:
            put_varint(out_details, j)
            put_varint(out_details, m)
    out_table, out_patterns = bytearray(), bytearray()
    nruns = 0
    for line, head, seq, rs in patterns:
        out_table += struct.pack("<I", len(out_patterns))
        put_varint(out_patterns, line_no[line])
        put_str(out_patterns, head)
        put_varint(out_patterns, len(seq))
        for p, no_on, no_off, platform in seq:
            put_varint(out_patterns, p * 8 + no_on + 2 * no_off + 4 * bool(platform))
            if platform:
                put_str(out_patterns, platform)
        profs = sorted({r[2] for r in rs})
        put_varint(out_patterns, len(profs))
        for prof in profs:
            for run, wait in prof:
                put_varint(out_patterns, run * 2 + (wait > 0))
                if wait:
                    put_varint(out_patterns, wait)
        put_varint(out_patterns, len(rs))
        prev = 0
        for start, service, prof in rs:
            put_varint(out_patterns, start - prev)
            put_varint(out_patterns, service)
            if len(profs) > 1:
                put_varint(out_patterns, profs.index(prof))
            prev = start
        nruns += len(rs)
    out_table += struct.pack("<I", len(out_patterns))
    title = clean_text(args.title) or next((a for a in agencies.values() if a), "Timetable")
    credit = clean_text(args.credit)
    if not credit:
        info = next(feed.rows("feed_info.txt"), {})
        who = [clean_text(info.get("feed_publisher_name"))] + [a for a in agencies.values()]
        credit = "Timetable data: " + ", ".join(list(dict.fromkeys(w for w in who if w))[:8]) + "."
    out_credit = bytearray()
    put_str(out_credit, title)
    put_str(out_credit, credit)

    head = bytearray(b"ALTRN\0" + struct.pack("<HiiIIIII", 1, first, last, len(places), len(patterns), nruns, len(lines), len(service_bits)))
    at = 128
    body = [out_lines, out_services, out_index, out_words, out_places, out_details, out_table, out_patterns, out_credit]
    for b in body:
        head += struct.pack("<II", at, len(b))
        at += len(b)
    head += bytes(128 - len(head))
    with open(args.out, "wb") as f:
        f.write(head)
        for b in body:
            f.write(b)
    print("mktransit: %s: %d places, %d lines, %d runs in %d patterns, %s to %s, %.1f KB%s" %
          (args.out, len(places), len(lines), nruns, len(patterns), EPOCH + datetime.timedelta(first),
           EPOCH + datetime.timedelta(last), at / 1024, "; %d runs without times left out" % skipped if skipped else ""))


def main():
    ap = argparse.ArgumentParser(description="Makes a timetable file for the Almanac's Transit app from a GTFS feed.")
    ap.add_argument("feed", help="the agency's GTFS zip (or a folder with its files)")
    ap.add_argument("out", help="the file to write, such as mytown.transit")
    ap.add_argument("--title", default="", help="its name on the device (the agency's)")
    ap.add_argument("--from", dest="first", help="the first day, 2026-12-13 (today)")
    ap.add_argument("--to", dest="last", help="the last day (the feed's, at most 400 days on)")
    ap.add_argument("--bbox", help="only stops in south,west,north,east")
    ap.add_argument("--agency", help="only lines of agencies with this in their name")
    ap.add_argument("--lines", help="only these lines, by short or long name, with commas")
    ap.add_argument("--credit", default="", help="the credit the feed's terms ask for")
    build(ap.parse_args())


if __name__ == "__main__":
    main()
