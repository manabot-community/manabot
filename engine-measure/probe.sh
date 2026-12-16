#!/bin/bash
set -eu
export CARGO_BUILD_JOBS=2 RAYON_NUM_THREADS=2
out=$PWD/.lf/scratch/engine-measure
deps=$PWD/managym/target/release/deps
/usr/bin/lockf -k /tmp/manabot-native-build.lock rustc -O --edition=2021 -L dependency="$deps" --extern managym="$deps/libmanagym.rlib" "$out/order.rs" -o "$out/order"
for n in 4 8 16; do
    /usr/bin/time -l "$out/order" "$n" 128 > "$out/order-$n.out" 2> "$out/order-$n.time"
    cat "$out/order-$n.out"
    grep instructions "$out/order-$n.time"
done
bash "$out/profile.sh" order 3 "$out/order" 16 1024
