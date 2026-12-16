#!/bin/bash
set -eu
export CARGO_BUILD_JOBS=2 RAYON_NUM_THREADS=2
out=$PWD/.lf/scratch/engine-measure
tmp=$(cat "$out/temp")
deps=$PWD/managym/target/release/deps
/usr/bin/lockf -k /tmp/manabot-native-build.lock rustc -O --edition=2021 -L dependency="$deps" --extern managym="$tmp/libmanagym.rlib" "$out/next.rs" -o "$tmp/next"
for n in 4 8 16; do
    /usr/bin/time -l "$tmp/next" "$n" 1024 > "$out/next-$n.out" 2> "$out/next-$n.time"
    cat "$out/next-$n.out"
    grep instructions "$out/next-$n.time"
done
bash "$out/profile.sh" next 2 "$tmp/next" 16 6144
