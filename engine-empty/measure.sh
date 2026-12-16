#!/bin/bash
set -eu
export CARGO_BUILD_JOBS=2 RAYON_NUM_THREADS=2
out=$PWD/$(dirname "$0")
prev=$PWD/.lf/scratch/engine-measure
deps=$PWD/managym/target/release/deps
bin=$PWD/managym/target/release/examples
lock=(/usr/bin/lockf -k /tmp/manabot-native-build.lock)
build=(cargo build --locked --release --manifest-path managym/Cargo.toml)
run() {
    tag=$1; shift
    /usr/bin/time -l "$@" >"$out/$tag.out" 2>"$out/$tag.time"
    tail -1 "$out/$tag.out"
    grep instructions "$out/$tag.time"
}
"${lock[@]}" "${build[@]}" --example bench_steps --example bench_search
"${lock[@]}" rustc -O --edition=2021 -L dependency="$deps" --extern managym="$deps/libmanagym.rlib" --extern rand="$deps/librand-7a165600320e86e6.rlib" --extern rand_chacha="$deps/librand_chacha-06e8a58295b6730e.rlib" "$prev/view.rs" -o "$out/view"
run head-bench_steps "$bin/bench_steps"
run head-view "$out/view"
run head-bench_search "$bin/bench_search"
run head2-view "$out/view"
run head2-bench_steps "$bin/bench_steps"
rm "$out/view"
args=(leyline-retarget ojer-history ojer-order tyrant-doublers valiant-history manifold-combat sunspine-entry get-out-targets --sizes 4,8,16)
"${lock[@]}" "${build[@]}" --features benchmark --example bench_states
"$bin/bench_states" "${args[@]}" > "$out/boards.jsonl"
"$bin/bench_states" "${args[@]}" --allocations > "$out/alloc.jsonl"
"$bin/bench_states" ojer-order --sizes 4,8,16 --recipes > "$out/ojer-recipes.jsonl"
sed '/^for n in \[4,8,16\]:/,$d' "$prev/check.py" > "$out/check.py"
uv run --no-sync python "$out/check.py" > "$out/summary.txt"
head -4 "$out/summary.txt"
uv run --no-sync python "$out/compare.py"

