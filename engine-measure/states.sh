#!/bin/bash
set -eu
export CARGO_BUILD_JOBS=2 RAYON_NUM_THREADS=2
out=$PWD/.lf/scratch/engine-measure
args=(leyline-retarget ojer-history ojer-order tyrant-doublers valiant-history manifold-combat sunspine-entry get-out-targets --sizes 4,8,16)
/usr/bin/lockf -k /tmp/manabot-native-build.lock cargo run --locked --release --features benchmark --example bench_states --manifest-path managym/Cargo.toml -- "${args[@]}" > "$out/boards.jsonl"
managym/target/release/examples/bench_states "${args[@]}" --allocations > "$out/alloc.jsonl"
uv run --no-sync python "$out/check.py"
