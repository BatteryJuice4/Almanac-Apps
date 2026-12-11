#!/bin/sh
# tools/getxrefs.sh [--test-data]: downloads OpenBible.info's cross-references (CC BY 4.0:
# the Treasury of Scripture Knowledge and others, with readers' votes), checks the
# SHA-256 sum, and makes build/bibles/xref.bin with tools/mkbible (up to 20 references a
# verse, the most voted, positive votes only; crates/bible/src/xref.rs). Copy it to the
# card's PDA/appdata/bible/ beside the translations.
#
# --test-data also makes tests/data/bible/xref/xref.bin: only references from the tests'
# chapters (committed, with its attribution in the file's about lines).
#
# OpenBible.info updates the file now and then: a changed sum stops the script, so new
# data is looked at first. Update the sum below after checking it.
set -e
here=$(cd "$(dirname "$0")/.." && pwd)
out="$here/build/bibles"
mkdir -p "$out/src"
[ -d "$HOME/.cargo/bin" ] && PATH="$HOME/.cargo/bin:$PATH"
export CARGO_TARGET_DIR="$here/build/rust" CARGO_INCREMENTAL=0
cargo build -q --release --manifest-path "$here/tools/mkbible/Cargo.toml"
mk="$CARGO_TARGET_DIR/release/mkbible"

z="$out/src/cross-references.zip"
[ -f "$z" ] || curl -sSfL -o "$z" "https://a.openbible.info/data/cross-references.zip"
echo "ec8144fd34f09d0f4790f1ea13f38a61d3e9d2ac98852343a9f2647c9781d85f  $z" | sha256sum -c --quiet - ||
    { echo "getxrefs: the data's sum changed: check the new file"; exit 1; }
"$mk" --xref "$z" "$out/xref.bin" --date 2026-12-07

[ "$1" = "--test-data" ] || exit 0
mkdir -p "$here/tests/data/bible/xref"
"$mk" --xref "$z" "$here/tests/data/bible/xref/xref.bin" --date 2026-12-07 \
    --only GEN:1,GEN:2,PSA:23,MAT:5,JHN:1,JHN:2,JHN:3,JUD:1
