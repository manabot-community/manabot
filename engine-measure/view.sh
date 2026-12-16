#!/bin/bash
set -eu
export CARGO_BUILD_JOBS=2 RAYON_NUM_THREADS=2
out=$PWD/.lf/scratch/engine-measure
tmp=$(cat "$out/temp")
sed -e 's@serde_json::json!({"step_prefix_samples_s":samples})@samples.len()@' -e "s|^mod curated;|#[path=\"$PWD/managym/examples/curated/mod.rs\"] mod curated;|" -e '/^            env.step(action as i64).unwrap();/a\
            for viewer in 0..2 {std::hint::black_box(env.observation_for_player(viewer).unwrap());}
' managym/examples/bench_steps.rs > "$out/view.rs"
for side in base head; do
    root=$PWD
    if [[ $side == base ]]; then root=$tmp; fi
    deps=$root/managym/target/release/deps
    /usr/bin/lockf -k /tmp/manabot-native-build.lock rustc -O --edition=2021 -L dependency="$deps" --extern managym="$deps/libmanagym.rlib" --extern rand="$deps/librand-7a165600320e86e6.rlib" --extern rand_chacha="$deps/librand_chacha-06e8a58295b6730e.rlib" "$out/view.rs" -o "$tmp/$side-view"
    /usr/bin/time -l "$tmp/$side-view" > "$out/$side-view.out" 2> "$out/$side-view.time"
    cat "$out/$side-view.out"
    grep instructions "$out/$side-view.time"
done
bash "$out/profile.sh" head-view 6 "$tmp/head-view"
