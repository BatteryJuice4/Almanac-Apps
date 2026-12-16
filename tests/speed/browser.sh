#!/bin/sh
# The Browser's speed and memory on the device: builds it optimized for the simulator,
# makes the big pages (mkpages.py), runs browser.txt at a device's speed with --work-log
# and sums each STEP's work (processor, display, storage; the device's ms, estimated).
#
#   PDA_SIM_BUILD=../Pico-PDA/build-sim tests/speed/browser.sh [DEVICE]   (default rev1)
#
# Network time is not counted (the simulator's web answers at once).
set -e
here=$(cd "$(dirname "$0")/../.." && pwd)
dev=${1:-rev1}
sim=${PDA_SIM_BUILD:?set PDA_SIM_BUILD to a build-sim folder}
out="$here/build/speed"
mkdir -p "$out/pkg/browser.pda"
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$here/build/rust}"
(cd "$here/rust" && cargo build -q -p cargo-pda)
"$CARGO_TARGET_DIR/debug/cargo-pda" build --sim --release --manifest-path "$here/apps/browser.pda/Cargo.toml" \
    --out "$out/pkg/browser.pda" > /dev/null
cp "$here/apps/browser.pda/manifest.json" "$out/pkg/browser.pda/"
python3 "$here/tests/speed/mkpages.py" "$out/pages" > /dev/null
sed "s#@HERE@#$here#g; s#@BUILT@#$out/pkg#g; s#@PAGES@#$out/pages#g; s#@DEVICE@#$dev#g" \
    "$here/tests/speed/browser.txt" > "$out/browser.txt"
"$sim/pda-sim" --headless --script "$out/browser.txt" --panel ls044 --work-log "$out/work.tsv" \
    --out-dir "$out" --data-dir "$out/data" --clean-data > "$out/browser.log" 2>&1 || {
    tail -20 "$out/browser.log"; exit 1; }
python3 - "$out/browser.txt" "$out/work.tsv" "$out/browser.log" "$dev" <<'PY'
import sys
script, work, log, dev = sys.argv[1:]
lines = open(script).read().split("\n")
steps = [(i + 1, l.split("# STEP", 1)[1].strip()) for i, l in enumerate(lines) if "# STEP" in l]
rows = [r.rstrip("\n").split("\t") for r in open(work) if r.strip() and not r.startswith("#")]
def step_of(n):
    s = None
    for at, name in steps:
        if n >= at:
            s = name
    return s
tot = {}
for r in rows:
    try:
        n = int(r[0])
    except ValueError:
        continue
    s = step_of(n)
    if s is None:
        continue
    t = tot.setdefault(s, [0.0, 0.0, 0.0, 0])
    t[0] += float(r[2]); t[1] += float(r[4]); t[2] += float(r[5]); t[3] += int(float(r[3]))
print(f"Browser on {dev} (estimated device ms; network not counted)")
print(f"{'step':44} {'cpu ms':>8} {'display':>8} {'storage':>8} {'k instr':>10}")
for _, name in steps:
    t = tot.get(name, [0, 0, 0, 0])
    print(f"{name:44} {t[0]:8.0f} {t[1]:8.0f} {t[2]:8.0f} {t[3]:10d}")
for l in open(log):
    if " memory: " in l or " speed: " in l:
        print(l.split(" I ", 1)[-1].rstrip())
PY
