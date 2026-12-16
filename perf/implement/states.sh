set -eu
export CARGO_BUILD_JOBS=2 RAYON_NUM_THREADS=1
d=.lf/scratch/perf/implement
/usr/bin/lockf -k /tmp/manabot-native-build.lock cargo build --locked --release --features benchmark --example bench_states --manifest-path managym/Cargo.toml
cp managym/target/release/examples/bench_states "$d/head/"
cd "$d"
for rev in base head; do
  /usr/bin/time -l "$rev/bench_states" ral-storm ral-double-storm amalia-explore lively-dirge impending-overlords --sizes 4,8,16 >"$rev/states.jsonl" 2>"$rev/states.time"
  /usr/bin/time -l "$rev/bench_states" impending-overlords --allocations --layers characteristics,step:choice,step:resolve,search --sizes 4,8,16 >"$rev/alloc.jsonl" 2>"$rev/alloc.time"
  tail -1 "$rev/states.jsonl"
  tail -1 "$rev/alloc.jsonl"
done
for rev in base head; do
  "$rev/bench_states" impending-overlords --recipes --sizes 4,8,16 > "$rev/observations.jsonl"
  shasum -a 256 "$rev/observations.jsonl"
done
cmp base/observations.jsonl head/observations.jsonl
