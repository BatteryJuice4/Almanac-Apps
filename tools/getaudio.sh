#!/bin/sh
# tools/getaudio.sh web|bsb [BOOK...] [--out DIR]: downloads a public-domain audio Bible,
# a file a chapter, for the Bible app's Listen (crates/bible/src/audio.rs matches the files
# to chapters by name). Copy the folder it makes to the card's PDA/music/Bible/.
#
#   web   The World English Bible read aloud, from eBible.org: so far only Mark and
#         Ephesians (22 chapters, one zip of about 97 MB; checked 2026-12-18),
#         https://ebible.org/engwebp/mp3/. eBible.org: "The World English
#         Bible is in the Public Domain" (copr.htm there; "World English Bible" is its
#         trademark: a changed text may not be called that).
#   bsb   The Berean Standard Bible read by Frederick Surrey, from openbible.com, a chapter
#         a file (about 4 MB each, 3.9 GB for the whole Bible): give the books wanted by their
#         USFM codes (GEN, PSA, JHN, ...), or none for all. bereanbible.com: "These audio
#         versions of God's Word have been dedicated to the public domain (CC0 1.0)."
#
# LibriVox's King James recordings (public domain in the USA) are another source, but most
# of their files hold several chapters each; files named by book and chapter
# ("John 3.mp3") are matched too, wherever they come from.
#
# Output: build/audio/WEB/ or build/audio/BSB/ (or DIR/WEB, DIR/BSB). Files already there
# are not fetched again.
set -e
here=$(cd "$(dirname "$0")/.." && pwd)
what="$1"
[ -n "$what" ] && shift
out="$here/build/audio"
books=""
while [ $# -gt 0 ]; do
    case "$1" in
    --out) out="$2"; shift 2 ;;
    *) books="$books $(echo "$1" | tr 'a-z' 'A-Z')"; shift ;;
    esac
done
agent="almanac-getaudio"

case "$what" in
web)
    dir="$out/WEB"
    mkdir -p "$dir"
    z="$out/engwebp_mp3.zip"
    if [ ! -f "$z" ]; then
        curl -sSfL -A "$agent" -o "$z.part" https://ebible.org/engwebp/mp3/engwebp_mp3.zip
        mv "$z.part" "$z"
    fi
    (cd "$dir" && unzip -qjo "$z" '*.mp3')
    [ -z "$books" ] || for f in "$dir"/*.mp3; do  # only the books asked for
        keep=""
        for b in $books; do case "$(basename "$f")" in *_"$b"_*) keep=1 ;; esac; done
        [ -n "$keep" ] || rm -f "$f"
    done
    ;;
bsb)
    dir="$out/BSB"
    base=https://openbible.com/audio/bsb_frederick_surrey
    mkdir -p "$dir"
    # the folder's listing names every file: BSB_01_Gen_001_FS.mp3
    curl -sSfL -A "$agent" "$base/" | grep -o 'href="BSB_[0-9]*_[A-Za-z0-9]*_[0-9]*_FS\.mp3"' |
        sed 's/^href="//; s/"$//' | sort -u > "$out/bsb-files.txt"
    [ -s "$out/bsb-files.txt" ] || { echo "getaudio: openbible.com's listing could not be read"; exit 1; }
    n=0
    while read -r f; do
        code=$(echo "$f" | cut -d_ -f3 | tr 'a-z' 'A-Z')
        [ "$code" = TTS ] && code=TIT
        if [ -n "$books" ]; then
            case " $books " in *" $code "*) ;; *) continue ;; esac
        fi
        if [ ! -f "$dir/$f" ]; then
            curl -sSfL -A "$agent" -o "$dir/$f.part" "$base/$f" && mv "$dir/$f.part" "$dir/$f"
        fi
        n=$((n + 1))
    done < "$out/bsb-files.txt"
    [ "$n" -gt 0 ] || { echo "getaudio: no chapters of$books in the listing"; exit 1; }
    ;;
*)
    sed -n '2,/^set -e/p' "$0" | grep '^#' | sed 's/^# \{0,1\}//'
    exit 1
    ;;
esac
echo "getaudio: $(ls "$dir" | grep -c '\.mp3$') chapters in $dir: copy the folder to the card's PDA/music/Bible/"
