#!/bin/sh
# tools/getformats.sh: downloads public-domain Bibles in the other formats the Bible app
# imports (OSIS, Zefania, VPL), checks their SHA-256 sums, and cuts the tests' chapters
# from them into tests/data/bible/{osis,zefania,zefania-ru,vpl}/ (committed: the tests need no
# download). The whole files stay in build/bibles/fmt/ for trying the importer on:
#   cargo test --release --manifest-path crates/bible/Cargo.toml --test memory -- --nocapture
# with BIBLE_ZIP=build/bibles/fmt/<file>, or tools/mkbible <file> out.bible.
#
# Sources (all public domain): the KJV in CrossWire-style OSIS and the Open English Bible
# (US) in OSIS from github.com/seven1m/open-bibles; the KJV+ and the Russian Synodal in
# Zefania XML from github.com/kohelet-net-admin/zefania-xml-bibles and open-bibles; the
# KJV's VPL zip from eBible.org. The USX test file (tests/data/bible/usx/kjv-usx.zip) was
# made from tests/data/bible/usfm/kjv by usfm-grammar 3.2.3's to_usx (pip), once.
set -e
here=$(cd "$(dirname "$0")/.." && pwd)
src="$here/build/bibles/fmt"
mkdir -p "$src"

get() { # file url sum
    [ -f "$src/$1" ] || curl -sSfL -o "$src/$1" "$2"
    echo "$3  $src/$1" | sha256sum -c --quiet - || { echo "getformats: $1's sum changed: check the new text"; exit 1; }
}
ob=https://raw.githubusercontent.com/seven1m/open-bibles/master
get eng-kjv.osis.xml $ob/eng-kjv.osis.xml eeeae647fc28360ce47f9c0d5cc3b397b7fdd9913fe53dc9f44eb6deee50e253
get eng-us-oeb.osis.xml $ob/eng-us-oeb.osis.xml a3f61aababbf4c4fcefc9324e5a86f94e3367965bb4074c290826bfda5f10646
get rus-synodal.zefania.xml $ob/rus-synodal.zefania.xml 5ccd097980d85790d36525859cc9092ba7a31671dcdd46e4fa659f1d7fa57769
get kjv_zef.xml "https://raw.githubusercontent.com/kohelet-net-admin/zefania-xml-bibles/master/Bibles/ENG/King%20James/KJV%2B/SF_2009-01-20_ENG_KJV_(KJV%2B).xml" dbcf455127e84114d2ae3fd868a43cdc501a3713af10404c4a489ac6ff951099
get kjv_vpl.zip https://ebible.org/Scriptures/eng-kjv_vpl.zip 8db5f956138a848a811f4e62b8f30ab3ef71c8d136559f919ac9ec5346b1b441

t="$here/tests/data/bible"
rm -rf "$t/osis" "$t/zefania" "$t/zefania-ru" "$t/vpl"
mkdir -p "$t/osis" "$t/zefania" "$t/zefania-ru" "$t/vpl"
python3 -B -I - "$src" "$t" <<'PY'
import os, re, sys, zipfile, io
import xml.dom.minidom
src, t = sys.argv[1], sys.argv[2]

def balance(x):
    """A piece of XML with stray end tags dropped and open elements closed."""
    out, stack, at = [], [], 0
    for m in re.finditer(r'<!--.*?-->|<(/?)([A-Za-z][\w:.-]*)[^>]*?(/?)>', x, re.S):
        out.append(x[at:m.start()])
        at = m.end()
        if m.group(0).startswith("<!--") or m.group(3):
            out.append(m.group(0))
        elif m.group(1):
            if stack and stack[-1] == m.group(2):
                stack.pop()
                out.append(m.group(0))
        else:
            stack.append(m.group(2))
            out.append(m.group(0))
    out.append(x[at:])
    return "".join(out) + "".join(f"</{n}>" for n in reversed(stack))

def cut_osis(path, want, out):
    s = open(path, encoding="utf-8").read()
    books = [m.start() for m in re.finditer(r'<div type="book"', s)]
    end = s.index("</osisText>")
    head = re.sub(r'<div type="bookGroup"[^>]*>', "", s[:books[0]])
    parts = [head]
    for i, b in enumerate(books):
        body = s[b:books[i + 1] if i + 1 < len(books) else end]
        bid = re.match(r'<div type="book" osisID="([^"]+)"', body).group(1)
        if bid not in want:
            continue
        body = re.sub(r'(\s*</div>)+\s*$', "", body)
        starts = [m.start() for m in re.finditer(r'<chapter (?!eID=)(?![^>]*\seID=)[^>]*>', body)]
        if not starts:
            print("no chapters in", bid)
            continue
        parts.append(body[:starts[0]])
        for k, c in enumerate(starts):
            tag = re.match(r'<chapter [^>]*>', body[c:]).group(0)
            m2 = re.search(r'(?:osisID|osisRef|sID)="[^".]+\.(\d+)', tag)
            if not m2:
                print("odd chapter tag", tag[:120]); continue
            n = int(m2.group(1))
            if n in want[bid]:
                parts.append(balance(body[c:starts[k + 1] if k + 1 < len(starts) else len(body)]))
        parts.append("</div>\n")
    parts.append("</osisText>\n</osis>\n")
    data = "".join(parts)
    open(out, "w", encoding="utf-8").write(data)
    xml.dom.minidom.parseString(data.encode())  # well-formed

def cut_zef(path, want, out):
    s = open(path, encoding="utf-8-sig").read()
    first = s.index("<BIBLEBOOK")
    parts = [s[:first]]
    for m in re.finditer(r'<BIBLEBOOK [^>]*>.*?</BIBLEBOOK>', s, re.S):
        n = int(re.search(r'bnumber="(\d+)"', m.group(0)).group(1))
        if n not in want:
            continue
        book = m.group(0)
        parts.append(re.match(r'<BIBLEBOOK [^>]*>', book).group(0) + "\n")
        for c in re.finditer(r'\s*<CHAPTER cnumber="(\d+)">.*?</CHAPTER>', book, re.S):
            if int(c.group(1)) in want[n]:
                parts.append(c.group(0))
        parts.append("\n  </BIBLEBOOK>\n")
    parts.append("</XMLBIBLE>\n")
    data = "".join(parts)
    xml.dom.minidom.parseString(data.encode())
    open(out, "w", encoding="utf-8").write(data)

kjv = {"Gen": {1, 2}, "Ps": {23}, "Matt": {5}, "John": {1, 2, 3}, "Jude": {1}, "Tob": {1}}
cut_osis(f"{src}/eng-kjv.osis.xml", kjv, f"{t}/osis/kjv.osis.xml")
# zipped (deflated), as such files are often given out: the tests read it a piece at a time
with zipfile.ZipFile(f"{t}/osis/kjv-osis.zip", "w", zipfile.ZIP_DEFLATED) as zf:
    zf.write(f"{t}/osis/kjv.osis.xml", "kjv.osis.xml")
os.remove(f"{t}/osis/kjv.osis.xml")
cut_osis(f"{src}/eng-us-oeb.osis.xml", {"Ruth": {1}, "Ps": {1, 2}, "Matt": {5}, "John": {3}}, f"{t}/osis/oeb.osis.xml")
cut_zef(f"{src}/kjv_zef.xml", {1: {1}, 19: {23}, 40: {5}, 43: {3}, 65: {1}}, f"{t}/zefania/kjv.xml")
cut_zef(f"{src}/rus-synodal.zefania.xml", {1: {1}, 43: {1, 3}}, f"{t}/zefania-ru/rst.xml")

# eBible.org's VPL zip, cut: its text, XML and SQL files and the about page, as it has them
z = zipfile.ZipFile(f"{src}/kjv_vpl.zip")
keep = {"GEN": {1, 2}, "PSA": {23}, "MAT": {5}, "JOH": {1, 2, 3}, "JHN": {1, 2, 3}, "JUD": {1}, "TOB": {1}}
def wanted(b, c):
    return b in keep and int(c) in keep[b]
out = zipfile.ZipFile(f"{t}/vpl/kjv-vpl.zip", "w", zipfile.ZIP_DEFLATED)
for info in z.infolist():
    data = z.read(info).decode("utf-8-sig")
    name = info.filename
    if name.endswith("_vpl.txt"):
        data = "".join(l for l in data.splitlines(True) if re.match(r"(\S+) (\d+):", l) and wanted(*re.match(r"(\S+) (\d+):", l).groups()))
    elif name.endswith("_vpl.xml"):
        lines = data.splitlines(True)
        data = lines[0] + "".join(l for l in lines[1:] if re.match(r'<v b="(\w+)" c="(\d+)"', l) and wanted(*re.match(r'<v b="(\w+)" c="(\d+)"', l).groups())) + "</verseFile>\n"
    elif name.endswith(".sql"):
        data = "\n".join(data.splitlines()[:40]) + "\n"
    elif not name.endswith(".htm"):
        continue
    out.writestr(name, data.encode("utf-8"))
out.close()
PY
ls -la "$t/osis" "$t/zefania" "$t/zefania-ru" "$t/vpl"
