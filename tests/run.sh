#!/bin/sh
# tests/run.sh [--update-refs] [NAME...]: runs the apps' screen tests in the OS's simulator.
#
# Each tests/NAME.txt is a simulator script (os/sim/README.md) run headless on the
# device's own panel (ls044, or "# panel: ..." in its first three lines) in mono and, when
# its first lines say "# themes: both", also in color on the 8-color 2.7" panel (jdi027:
# the ls044 is black and white), comparing each `check` with
# tests/ref/. In the scripts @APPS@ is this repo's apps/ folder and @OS@ the os/ submodule
# (whose test data some scripts share). --update-refs writes the pictures instead: look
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
        third_party/sht4x-driver third_party/bme280-driver third_party/scd4x-driver
    sim="$here/build/os-sim"
    gen=""; command -v ninja >/dev/null 2>&1 && gen="-G Ninja"
    cmake -S os/sim -B "$sim" $gen >/dev/null
    cmake --build "$sim" --target pda-sim
fi

names="$*"
[ -n "$names" ] || names=$(cd tests && ls *.txt | sed 's/\.txt$//')
fail=0
for name in $names; do
    s="tests/$name.txt"
    panel=$(head -3 "$s" | sed -n 's/^# panel: \([a-z0-9]*\).*/\1/p')
    [ -n "$panel" ] || panel=ls044
    themes="mono"; head -3 "$s" | grep -q "^# themes: both" && themes="mono color"
    sed "s#@APPS@#$here/apps#g; s#@OS@#$here/os#g; s#@HERE@#$here#g" "$s" > "$out/$name.txt"
    for t in $themes; do
        flag=""; p=$panel
        if [ "$t" = color ]; then
            flag="--color"
            [ "$panel" = ls044 ] && p=jdi027
        fi
        if "$sim/pda-sim" --headless --script "$out/$name.txt" $flag --panel "$p" \
            --ref-dir "$here/tests/ref" --out-dir "$out" $update \
            --data-dir "$out/data-$name-$t" --clean-data > "$out/$name-$t.log" 2>&1; then
            echo "tests: $name ($t) ok"
            # tests/NAME.post: checks run on what the app left (its data folder as $1)
            if [ -x "tests/$name.post" ] && ! "tests/$name.post" "$out/data-$name-$t"; then
                echo "tests: $name ($t) FAILED in tests/$name.post"
                fail=1
            fi
        else
            grep -E " E |check|fail" "$out/$name-$t.log" | head -20
            echo "tests: $name ($t) FAILED (log: $out/$name-$t.log)"
            fail=1
        fi
    done
done
[ -z "$update" ] || echo "tests: pictures written: look at tests/ref/ before committing"
[ $fail = 0 ] && echo "tests: all passed"
exit $fail
