#!/bin/sh
# tools/getbibles.sh [--test-data]: downloads the three translations the Bible app ships
# with (eBible.org's USFM, all public domain; docs/bible.md), checks their SHA-256 sums,
# and makes build/bibles/{kjv,web,bsb}.bible with tools/mkbible. Copy those to the card's
# PDA/appdata/bible/.
#
# --test-data also cuts a few chapters from each into tests/data/bible/usfm/ and makes
# the tests' small files in tests/data/bible/device/ (committed: the tests need no
# download).
#
# eBible.org updates its files now and then: a changed sum stops the script, so a new
# text is looked at before it is used. Update the sums below after checking it.
set -e
here=$(cd "$(dirname "$0")/.." && pwd)
out="$here/build/bibles"
mkdir -p "$out/src"
[ -d "$HOME/.cargo/bin" ] && PATH="$HOME/.cargo/bin:$PATH"
export CARGO_TARGET_DIR="$here/build/rust" CARGO_INCREMENTAL=0
cargo build -q --release --manifest-path "$here/tools/mkbible/Cargo.toml"
mk="$CARGO_TARGET_DIR/release/mkbible"
date=$(date +%Y-%m-%d)  # "converted" in the files; the tests use a fixed one

get() { # id sum
    z="$out/src/$1_usfm.zip"
    [ -f "$z" ] || curl -sSfL -o "$z" "https://ebible.org/Scriptures/$1_usfm.zip"
    echo "$2  $z" | sha256sum -c --quiet - || { echo "getbibles: $1's sum changed: check the new text"; exit 1; }
    rm -rf "$out/src/$1"; mkdir -p "$out/src/$1"
    (cd "$out/src/$1" && unzip -qo "$z")
}

get eng-kjv 2d88d0a00a0af0862457416c15656f617cfa64fe4c52b68cd8c4127302385508
get engwebp 97241a139e4ef0f0e8e544b28eb56e2cf2f3ccfdb7f40856851eb333e5065c1a
get engbsb 6afa872ce853160e8ef3b7c8f7a18fcaf37ee1de97ec1dd1fab272275e860564

kjv() { "$mk" "$1" "$2" --title "King James Version" --abbr KJV --lang en \
    --copyright "Public domain (outside the United Kingdom, where the Crown's letters patent apply)" \
    --source "eBible.org eng-kjv" --date "$date"; }
web() { "$mk" "$1" "$2" --title "World English Bible" --abbr WEB --lang en \
    --copyright "Public domain. \"World English Bible\" is a trademark of eBible.org." \
    --source "eBible.org engwebp" --date "$date"; }
bsb() { "$mk" "$1" "$2" --title "Berean Standard Bible" --abbr BSB --lang en \
    --copyright "Public domain" --source "eBible.org engbsb" --date "$date"; }

kjv "$out/src/eng-kjv" "$out/kjv.bible"
web "$out/src/engwebp" "$out/web.bible"
bsb "$out/src/engbsb" "$out/bsb.bible"

[ "$1" = "--test-data" ] || exit 0
# The tests' chapters: Genesis 1-2, Psalm 23, Matthew 5 (red letters), John 1-3, Jude,
# and Tobit 1 from the KJV (a deuterocanonical book).
t="$here/tests/data/bible"
date=2026-12-10
rm -rf "$t/usfm" "$t/device"; mkdir -p "$t/device"
for pair in eng-kjv:kjv engwebp:web engbsb:bsb; do
    id=${pair%%:*}; ab=${pair##*:}
    mkdir -p "$t/usfm/$ab"
    python3 -B -I - "$out/src/$id" "$t/usfm/$ab" <<'PY'
import os, re, sys
src, dst = sys.argv[1], sys.argv[2]
want = {"GEN": {1, 2}, "PSA": {23}, "MAT": {5}, "JHN": {1, 2, 3}, "JUD": {1}, "TOB": {1}}
for name in sorted(os.listdir(src)):
    if not name.endswith(".usfm"):
        continue
    text = open(os.path.join(src, name), encoding="utf-8").read()
    m = re.match(r"\\id (\S+)", text.lstrip("﻿"))
    if not m or m.group(1) not in want:
        continue
    parts = re.split(r"(?m)^(?=\\c \d+)", text)
    keep = [parts[0]] + [p for p in parts[1:] if int(re.match(r"\\c (\d+)", p).group(1)) in want[m.group(1)]]
    open(os.path.join(dst, name), "w", encoding="utf-8").write("".join(keep))
PY
    $ab "$t/usfm/$ab" "$t/device/$ab.bible" | sed "s#$here/##"
done
