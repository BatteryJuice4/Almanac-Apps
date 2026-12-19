#!/usr/bin/env python3
"""Tide stations for the Tides app, from NOAA CO-OPS (US National Ocean Service; its data is
in the public domain). Needs only Python 3 and the network.

  tools/mktides.py stations [--from stations.json] > apps/tides.pda/stations.txt
      The list of NOAA's stations with harmonic constants, a line each:
      id|name|state|latitude|longitude (the app searches it by name and by position).

  tools/mktides.py station ID [--name "Seattle, WA"] > seattle.tide
      One station's file (the app's format, described in crates/tidecalc/src/station.rs):
      copy it to the card's PDA/appdata/tides/. The app downloads stations itself too.

Stations elsewhere: write a .tide file by hand from the harmonic constants a harbour office
or hydrographic service publishes (amplitudes in metres, Greenwich phase lags in degrees).
"""
import json
import sys
import urllib.request

API = "https://api.tidesandcurrents.noaa.gov/mdapi/prod/webapi"
UA = {"User-Agent": "almanac-mktides/1.0"}

SMALL = {"of", "and", "the", "at", "on", "in", "de", "la", "del", "near", "entrance"}
KEEP = {"USCG", "NOAA", "US", "USN", "NAS", "AFB", "NE", "NW", "SE", "SW", "II", "III"}


def get(url):
    with urllib.request.urlopen(urllib.request.Request(url, headers=UA), timeout=120) as r:
        return json.loads(r.read().decode("utf-8"))


def title(name):
    """NOAA's names are in capitals: 'PORT ALLEN, HANAPEPE BAY' -> 'Port Allen, Hanapepe Bay'."""
    if name != name.upper():
        return name.strip()
    out = []
    for i, w in enumerate(name.split()):
        core = w.strip(",.()")
        if core in KEEP:
            out.append(w)
        elif i > 0 and core.lower() in SMALL:
            out.append(w.lower())
        else:
            out.append("-".join(p[:1].upper() + p[1:].lower() for p in w.split("-")))
    s = " ".join(out)
    # St. and Mc names: "Mcneil" -> "McNeil"
    return " ".join(w[:2] + w[2:3].upper() + w[3:] if w.startswith("Mc") and len(w) > 3 else w for w in s.split())


def stations(src):
    d = json.load(open(src)) if src else get(API + "/stations.json?type=harcon")
    rows = []
    for s in d["stations"]:
        name = title(s["name"]).replace("|", "/")
        rows.append((s["id"], name, (s.get("state") or "").strip(), s["lat"], s["lng"]))
    rows.sort(key=lambda r: (r[1].lower(), r[2]))
    for r in rows:
        print("%s|%s|%s|%.4f|%.4f" % r)
    print("%d stations" % len(rows), file=sys.stderr)


def station(sid, name):
    h = get(API + "/stations/%s/harcon.json?units=metric" % sid)
    d = get(API + "/stations/%s/datums.json?units=metric" % sid)
    info = get(API + "/stations/%s.json" % sid)["stations"][0]
    if not name:
        name = title(info["name"]) + (", " + info["state"] if info.get("state") else "")
    datums = {x["name"]: x["value"] for x in d.get("datums", [])}
    print("# Tides station: heights in metres, phases in degrees (Greenwich, UTC)")
    print("name: %s" % name)
    print("id: %s" % sid)
    print("source: NOAA CO-OPS")
    print("position: %.4f %.4f" % (info["lat"], info["lng"]))
    if "MSL" in datums and "MLLW" in datums:
        print("datum: MLLW %.3f" % (datums["MSL"] - datums["MLLW"]))
    else:
        print("datum: MSL 0")
    for c in h["HarmonicConstituents"]:
        if c["amplitude"]:
            print("%s %.3f %.1f" % (c["name"], c["amplitude"], c["phase_GMT"]))


def main(a):
    if a[:1] == ["stations"]:
        stations(a[a.index("--from") + 1] if "--from" in a else None)
    elif len(a) >= 2 and a[0] == "station":
        station(a[1], a[a.index("--name") + 1] if "--name" in a else None)
    else:
        print(__doc__, file=sys.stderr)
        sys.exit(2)


if __name__ == "__main__":
    main(sys.argv[1:])
