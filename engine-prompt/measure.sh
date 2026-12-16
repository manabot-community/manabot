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
"${lock[@]}" rustc -O --edition=2021 -L dependency="$deps" --extern managym="$deps/libmanagym.rlib" "$prev/next.rs" -o "$out/next"
for n in 4 8 16; do
    run next-$n "$out/next" "$n" 1024
    diff <(head -2 "$prev/next-$n.out") <(head -2 "$out/next-$n.out")
done
for bench in bench_steps bench_search; do run head-$bench "$bin/$bench"; done
for n in 4 8 16; do cp "$prev/order-$n.out" "$out/order-$n.out"; done
args=(leyline-retarget ojer-history ojer-order tyrant-doublers valiant-history manifold-combat sunspine-entry get-out-targets --sizes 4,8,16)
"${lock[@]}" "${build[@]}" --features benchmark --example bench_states
"$bin/bench_states" "${args[@]}" > "$out/boards.jsonl"
"$bin/bench_states" "${args[@]}" --allocations > "$out/alloc.jsonl"
"$bin/bench_states" ojer-order --sizes 4,8,16 --recipes > "$out/ojer-recipes.jsonl"
cp "$prev/check.py" "$out/check.py"
uv run --no-sync python "$out/check.py" > "$out/summary.txt"
head -3 "$out/summary.txt"
uv run --no-sync python "$out/compare.py"
rm "$out/next"
