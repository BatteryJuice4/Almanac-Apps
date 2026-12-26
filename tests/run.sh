#!/bin/sh
# tests/run.sh [--update-refs] [NAME...]: runs the apps' screen tests in the OS's simulator.
#
# Each tests/NAME.txt is a simulator script (os/sim/README.md) run headless on the
# device's own panel (ls044, or "# panel: ..." in its first three lines) in mono and, when
# its first lines say "# themes: both", also in color on the 8-color 2.7" panel (jdi027:
# the ls044 is black and white), comparing each `check` with
# tests/ref/. "# device: phone" runs it on the flip phone instead (its keys, no pen;
# os/docs/phone.md). "# random: repeat" makes the simulator's random numbers the same each run
# (keys, and what is drawn from them, such as emoji to compare). In the scripts @APPS@ is this repo's apps/ folder, @OS@ the os/ submodule
# (whose test data some scripts share) and @BUILT@ the folder of built native apps:
# each apps/NAME.pda with a Cargo.toml is built for the simulator with the Rust SDK
# (rust/, its cargo-pda) into build/pkg/NAME.pda, with its manifest and icon. --update-refs writes the pictures instead: look
# at every one before committing it.
#
# The simulator is built from os/ into build/os-sim, or taken from $PDA_SIM_BUILD (an OS
# checkout's build-sim) to save the time and disk space.
set -e
here=$(cd "$(dirname "$0")/.." && pwd)
cd "$here"
update=""
if [ "$1" = "--update-refs" ]; then
    update="--update-refs"
    shift
fi
out="$here/build/tests"
rm -rf "$out"
mkdir -p "$out"

sim="${PDA_SIM_BUILD:-}"
if [ -z "$sim" ]; then
    git -C os -c protocol.file.allow=always submodule update --init -q third_party/littlefs \
        third_party/rv3032-driver third_party/sharp-memory-lcd-driver \
        third_party/st25r3916b-driver third_party/tca8418-driver third_party/tsc2007-driver \
        third_party/sht4x-driver third_party/bme280-driver third_party/scd4x-driver \
        third_party/mipi-dbi-lcd-driver third_party/ft6x36-driver
    sim="$here/build/os-sim"
    gen=""; command -v ninja >/dev/null 2>&1 && gen="-G Ninja"
    cmake -S os/sim -B "$sim" $gen >/dev/null
    cmake --build "$sim" --target pda-sim
fi

# Native apps (Rust): cargo-pda from the rust/ submodule, which needs only its os/'s
# sdk/native (a sparse checkout from this repo's os/ objects, made again when its pin moves).
pkg="$here/build/pkg"
natives=$(ls -d apps/*.pda/Cargo.toml 2>/dev/null | sed 's#/Cargo.toml##')
if [ -n "$natives" ]; then
    [ -d "$HOME/.cargo/bin" ] && PATH="$HOME/.cargo/bin:$PATH"
    export CARGO_TARGET_DIR="$here/build/rust" CARGO_INCREMENTAL=0
    if [ ! -f rust/os/sdk/native/pda_app.ld ] ||
        [ "$(git -C rust/os rev-parse HEAD)" != "$(git -C rust ls-tree HEAD os | awk '{print $3}')" ]; then
        git -c protocol.file.allow=always submodule update --init -q rust
        rm -rf rust/os
        git clone -q --no-checkout --reference "$here/os" \
            "$(git -C rust config -f .gitmodules submodule.os.url)" rust/os
        git -C rust/os sparse-checkout set --no-cone /sdk/native/
        git -C rust/os checkout -q "$(git -C rust ls-tree HEAD os | awk '{print $3}')"
    fi
    (cd rust && cargo build -q -p cargo-pda)
    for crate in crates/*/Cargo.toml; do  # the apps' shared crates: their own unit tests
        [ -f "$crate" ] || continue
        if ! cargo test -q --manifest-path "$crate" > "$here/build/crate-test.log" 2>&1; then
            echo "tests: $(dirname "$crate") unit tests FAILED (log: build/crate-test.log)"
            exit 1
        fi
    done
    for app in $natives; do
        n=$(basename "$app")
        mkdir -p "$pkg/$n"
        "$CARGO_TARGET_DIR/debug/cargo-pda" build --sim --manifest-path "$here/$app/Cargo.toml" \
            --out "$pkg/$n" > /dev/null
        cp "$app/manifest.json" "$pkg/$n/"
        [ -f "$app/icon.pbm" ] && cp "$app/icon.pbm" "$pkg/$n/"
    done
fi

names="$*"
[ -n "$names" ] || names=$(cd tests && ls *.txt | sed 's/\.txt$//')
fail=0
for name in $names; do
    s="tests/$name.txt"
    panel=$(head -3 "$s" | sed -n 's/^# panel: \([a-z0-9]*\).*/\1/p')
    [ -n "$panel" ] || panel=ls044
    device=$(head -3 "$s" | sed -n 's/^# device: \([a-z0-9]*\).*/\1/p')
    themes="mono"; head -3 "$s" | grep -q "^# themes: both" && themes="mono color"
    random=""; head -3 "$s" | grep -q "^# random: repeat" && random="--repeat-random"  # keys the same each run
    sed "s#@APPS@#$here/apps#g; s#@OS@#$here/os#g; s#@HERE@#$here#g; s#@BUILT@#$pkg#g" "$s" \
        > "$out/$name.txt"
    for t in $themes; do
        flag=""; p=$panel
        if [ "$t" = color ]; then
            flag="--color"
            [ "$panel" = ls044 ] && p=jdi027
        fi
        screen="--panel $p"; [ -z "$device" ] || screen="--device $device"  # phone: its keys only
        if "$sim/pda-sim" --headless --script "$out/$name.txt" $flag $screen $random \
            --ref-dir "$here/tests/ref" --out-dir "$out" $update \
            --data-dir "$out/data-$name-$t" --clean-data > "$out/$name-$t.log" 2>&1; then
            echo "tests: $name ($t) ok"
            # tests/NAME.post: checks run on what the app left (its data folder as $1)
            if [ -x "tests/$name.post" ] && ! "tests/$name.post" "$out/data-$name-$t"; then
                echo "tests: $name ($t) FAILED in tests/$name.post"
                fail=1
            else
                rm -rf "$out/data-$name-$t"  # its copies of the apps fill a small drive
            fi
        else
            grep -E " E |check|fail" "$out/$name-$t.log" | head -20
            echo "tests: $name ($t) FAILED (log: $out/$name-$t.log)"
            fail=1
        fi
    done
done
# The compatibility check (os/docs/compatibility.md), on a full run: every app installs,
# starts and stays open on this system, the Lua apps as they are and the native ones as built.
if [ -z "$*" ] && command -v python3 >/dev/null 2>&1; then
    apps=""
    for a in apps/*.pda; do
        [ -f "$a/Cargo.toml" ] && a="$pkg/$(basename "$a")"
        apps="$apps $a"
    done
    if python3 os/tools/compat.py --sim "$sim/pda-sim" --out "$out/compat" $apps; then
        echo "tests: compat ok"
    else
        echo "tests: compat FAILED (log: $out/compat/compat.log)"
        fail=1
    fi
fi
[ -z "$update" ] || echo "tests: pictures written: look at tests/ref/ before committing"
[ $fail = 0 ] && echo "tests: all passed"
exit $fail
