#!/usr/bin/env python3
"""tools/mkstars.py: makes Sky's star list, apps/sky.pda/stars.lua.

Downloads the Yale Bright Star Catalogue, 5th edition (Hoffleit and Warren, 1991; the
copy kept by the Harvard-Smithsonian Center for Astrophysics, freely distributed), checks
its SHA-256 sum, and keeps the stars down to magnitude 4.5 plus any star a figure below
uses: J2000 position and magnitude only (facts, no text of the catalogue's).

The star names and the constellation figures are ours: the common names of bright stars
by their Bayer letters, and stick figures drawn for a small screen (not anyone's line set).

    tools/mkstars.py [CATALOG.gz]     (downloads it into build/ when not given)
"""
import gzip
import hashlib
import os
import sys
import urllib.request

URL = "http://tdc-www.harvard.edu/catalogs/bsc5.dat.gz"
SHA256 = "0471ced07fc241e625613baa689b2fa5f4b59fd733f731003e57d2d436036cdb"
LIMIT = 4.5

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))

# Common names, by Bayer letter and constellation (the catalogue has no names).
NAMES = {
    "Alp CMa": "Sirius", "Alp Car": "Canopus", "Alp Boo": "Arcturus", "Alp Lyr": "Vega",
    "Alp Aur": "Capella", "Bet Ori": "Rigel", "Alp CMi": "Procyon", "Alp Ori": "Betelgeuse",
    "Alp Eri": "Achernar", "Bet Cen": "Hadar", "Alp Aql": "Altair", "Alp Cru": "Acrux",
    "Alp Tau": "Aldebaran", "Alp Vir": "Spica", "Alp Sco": "Antares", "Bet Gem": "Pollux",
    "Alp PsA": "Fomalhaut", "Alp Cyg": "Deneb", "Bet Cru": "Mimosa", "Alp Leo": "Regulus",
    "Alp Gem": "Castor", "Alp UMi": "Polaris", "Gam Ori": "Bellatrix", "Eps Ori": "Alnilam",
    "Del Ori": "Mintaka", "Zet Ori": "Alnitak", "Kap Ori": "Saiph", "Alp UMa": "Dubhe",
    "Eta UMa": "Alkaid", "Zet UMa": "Mizar", "Eps UMa": "Alioth", "Bet Leo": "Denebola",
    "Bet Per": "Algol", "Alp Per": "Mirfak", "Alp And": "Alpheratz", "Alp Cas": "Schedar",
    "Lam Sco": "Shaula", "Bet Cyg": "Albireo", "Alp Hya": "Alphard", "Alp Ari": "Hamal",
    "Alp Cen": "Rigil Kentaurus", "Bet Tau": "Elnath", "Eps CMa": "Adhara", "Alp Peg": "Markab",
    "Alp Oph": "Rasalhague", "Alp CrB": "Alphecca", "Eps Sgr": "Kaus Australis",
    "Bet UMi": "Kochab", "Gam Dra": "Eltanin", "Alp Gru": "Alnair",
}

# Stick figures: each a constellation's name, where its label goes (a Bayer letter), and
# strokes, each a run of stars joined in turn ("Alp-Gam-Del" is two lines).
FIGURES = [
    ("Orion", "Eps", "Ori", ["Lam-Alp-Zet-Eps-Del-Gam-Lam", "Alp-Gam", "Zet-Kap", "Del-Bet"]),
    ("Big Dipper", "Del", "UMa", ["Eta-Zet-Eps-Del-Alp-Bet-Gam-Del"]),
    ("Little Dipper", "Bet", "UMi", ["Alp-Del-Eps-Zet-Bet-Gam-Eta-Zet"]),
    ("Cassiopeia", "Gam", "Cas", ["Bet-Alp-Gam-Del-Eps"]),
    ("Cygnus", "Gam", "Cyg", ["Alp-Gam-Eta-Bet", "Del-Gam-Eps"]),
    ("Lyra", "Zet", "Lyr", ["Alp-Zet-Del-Gam-Bet-Zet"]),
    ("Aquila", "Alp", "Aql", ["Gam-Alp-Bet", "Alp-Del-Lam", "Del-Zet"]),
    ("Leo", "The", "Leo", ["Eps-Mu-Zet-Gam-Eta-Alp", "Gam-Del-Bet-The-Alp", "Del-The"]),
    ("Scorpius", "Tau", "Sco",
     ["Bet-Del-Pi", "Del-Sig-Alp-Tau-Eps-Mu-Zet-Eta-The-Iot-Kap-Lam"]),
    ("Gemini", "Del", "Gem", ["Alp-Bet", "Alp-Tau-Eps-Mu", "Bet-Del-Zet-Gam"]),
    ("Taurus", "Alp", "Tau", ["Bet-Tau-Eps-Del-Gam-Alp-Zet"]),
    ("Canis Major", "Del", "CMa", ["Bet-Alp-Del-Eta", "Del-Eps"]),
    ("Canis Minor", "Bet", "CMi", ["Alp-Bet"]),
    ("Bootes", "Rho", "Boo", ["Alp-Rho-Gam-Bet-Del-Eps-Alp", "Alp-Eta"]),
    ("Virgo", "Gam", "Vir", ["Alp-Gam-Del-Eps", "Gam-Eta-Bet"]),
    ("Pegasus", "Alp", "Peg", ["Alp-Bet", "Gam-Alp", "Alp-Zet-The-Eps"]),
    ("Andromeda", "Del", "And", ["Alp-Del-Bet-Gam"]),
    ("Perseus", "Alp", "Per", ["Gam-Alp-Del-Eps-Zet", "Alp-Bet"]),
    ("Auriga", "Alp", "Aur", ["Alp-Bet-The", "Iot-Alp"]),
    ("Southern Cross", "Gam", "Cru", ["Alp-Gam", "Bet-Del"]),
    ("Sagittarius", "Phi", "Sgr",
     ["Gam-Del-Eps-Gam", "Del-Lam-Phi-Del", "Eps-Zet-Phi", "Phi-Sig-Tau-Zet"]),
    ("Corvus", "Del", "Crv", ["Gam-Del-Bet-Eps-Gam"]),
    ("Aries", "Bet", "Ari", ["Alp-Bet-Gam"]),
    ("Delphinus", "Alp", "Del", ["Alp-Bet-Del-Gam-Alp", "Bet-Eps"]),
    ("Corona Borealis", "Alp", "CrB", ["The-Bet-Alp-Gam-Del-Eps"]),
    ("Hercules", "Eta", "Her", ["Eps-Zet-Eta-Pi-Eps"]),
    ("Cepheus", "Zet", "Cep", ["Alp-Bet-Gam-Iot-Zet-Alp", "Alp-Iot"]),
    ("Centaurus", "Alp", "Cen", ["Alp-Bet"]),
]
# Taurus's figure borrows Auriga's Elnath (Bet Tau); Pegasus's square closes on Alpheratz.
EXTRA = [("Bet", "Tau", "Iot", "Aur"), ("Alp", "And", "Bet", "Peg"), ("Alp", "And", "Gam", "Peg")]


def read(path):
    with gzip.open(path, "rt", encoding="latin-1") as f:
        for line in f:
            if len(line) < 107 or not line[75:77].strip() or not line[102:107].strip():
                continue
            ra = (int(line[75:77]) + int(line[77:79]) / 60 + float(line[79:83]) / 3600) * 15
            dec = int(line[84:86]) + int(line[86:88]) / 60 + int(line[88:90]) / 3600
            if line[83] == "-":
                dec = -dec
            bayer, cons = line[7:10].strip(), line[11:14].strip()
            yield {"ra": ra, "dec": dec, "mag": float(line[102:107]),
                   "key": f"{bayer} {cons}" if bayer else None}


def main():
    path = sys.argv[1] if len(sys.argv) > 1 else os.path.join(HERE, "build", "bsc5.dat.gz")
    if not os.path.exists(path):
        os.makedirs(os.path.dirname(path), exist_ok=True)
        urllib.request.urlretrieve(URL, path)
    if hashlib.sha256(open(path, "rb").read()).hexdigest() != SHA256:
        sys.exit("mkstars: the catalogue's sum changed: check the new file")
    stars = list(read(path))
    # the brightest star of each Bayer letter (Alp1 and Alp2 Cen are one key)
    by_key = {}
    for s in stars:
        k = s["key"]
        if k and (k not in by_key or s["mag"] < by_key[k]["mag"]):
            by_key[k] = s
    needed = set(NAMES)
    lines = []
    for name, lab, cons, strokes in FIGURES:
        needed.add(f"{lab} {cons}")
        for stroke in strokes:
            run = stroke.split("-")
            for a, b in zip(run, run[1:]):
                lines.append((f"{a} {cons}", f"{b} {cons}"))
    for a, ac, b, bc in EXTRA:
        lines.append((f"{a} {ac}", f"{b} {bc}"))
    for a, b in lines:
        needed.update((a, b))
    missing = sorted(k for k in needed if k not in by_key)
    if missing:
        sys.exit("mkstars: not in the catalogue: " + ", ".join(missing))
    keep = [s for s in stars if s["mag"] <= LIMIT or (s["key"] in needed and by_key[s["key"]] is s)]
    keep.sort(key=lambda s: s["mag"])  # brightest first: drawn last, on top
    index = {id(s): i + 1 for i, s in enumerate(keep)}
    idx = lambda k: index[id(by_key[k])]

    out = ["-- stars.lua: made by tools/mkstars.py; do not edit. Stars to magnitude %.1f from the" % LIMIT,
           "-- Yale Bright Star Catalogue (5th edition, Hoffleit and Warren 1991): J2000 right",
           "-- ascension and declination in tenths of a degree, magnitude in tenths, brightest first.",
           "-- NAMES and FIGURES (star numbers, joined in pairs) are our own.",
           "local M = {}",
           "M.STARS = {"]
    row = []
    for s in keep:
        row.append("%d,%d,%d" % (round(s["ra"] * 10), round(s["dec"] * 10), round(s["mag"] * 10)))
        if len(row) == 8:
            out.append("  " + ", ".join(row) + ",")
            row = []
    if row:
        out.append("  " + ", ".join(row) + ",")
    out.append("}")
    out.append("M.NAMES = {")
    for k, n in sorted(NAMES.items(), key=lambda kv: idx(kv[0])):
        out.append('  [%d] = "%s",' % (idx(k), n))
    out.append("}")
    out.append("M.FIGURES = {")
    pos = 0
    for name, lab, cons, strokes in FIGURES:
        pairs = []
        for stroke in strokes:
            run = stroke.split("-")
            pairs += ["%d,%d" % (idx(f"{a} {cons}"), idx(f"{b} {cons}")) for a, b in zip(run, run[1:])]
        out.append('  {name = "%s", label = %d, %s},' % (name, idx(f"{lab} {cons}"), ", ".join(pairs)))
    extra = ", ".join("%d,%d" % (idx(f"{a} {ac}"), idx(f"{b} {bc}")) for a, ac, b, bc in EXTRA)
    out.append('  {name = "", %s},' % extra)
    out.append("}")
    out.append("return M")
    dest = os.path.join(HERE, "apps", "sky.pda", "stars.lua")
    with open(dest, "w") as f:
        f.write("\n".join(out) + "\n")
    print("mkstars: %d stars, %d names, %d figures -> %s" % (len(keep), len(NAMES), len(FIGURES), dest))


if __name__ == "__main__":
    main()
