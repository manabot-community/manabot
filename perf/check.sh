set -eu
dir=.lf/scratch/perf
export CARGO_BUILD_JOBS=2 RAYON_NUM_THREADS=1
case "$1" in
test)
  /usr/bin/lockf -k /tmp/manabot-native-build.lock cargo test --locked --manifest-path managym/Cargo.toml --features benchmark --example bench_states staples_reach_their_choices -- --test-threads 2 > "$dir/test.log" 2>&1 || { tail -45 "$dir/test.log"; exit 1; }
  tail "$dir/test.log";;
states)
  /usr/bin/lockf -k /tmp/manabot-native-build.lock cargo run --release --features benchmark --example bench_states --manifest-path managym/Cargo.toml -- ral-storm ral-double-storm amalia-explore lively-dirge impending-overlords --sizes 4,8,16 >"$dir/states.jsonl" 2>"$dir/states.log" || { tail -35 "$dir/states.log"; exit 1; }
  tail "$dir/states.log"; tail -1 "$dir/states.jsonl";;
esac
