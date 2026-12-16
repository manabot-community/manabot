set -eu
export CARGO_BUILD_JOBS=2 RAYON_NUM_THREADS=1
d="$PWD/.lf/scratch/perf/measure"
run_states() {
 /usr/bin/lockf -k /tmp/manabot-native-build.lock cargo run --locked --release --features benchmark --example bench_states --manifest-path managym/Cargo.toml -- "$@" --sizes 4,8,16 
}
run_states ral-storm ral-double-storm amalia-explore lively-dirge impending-overlords >"$d/states.jsonl"
run_states impending-overlords --allocations --layers characteristics,step:choice,step:resolve,search >"$d/alloc.jsonl"
tail -1 "$d/states.jsonl"
