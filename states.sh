set -eu
d=$PWD/.lf/scratch/perf
/usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1 RUSTC_WRAPPER=sccache cargo build --release --features benchmark --example bench_states --manifest-path managym/Cargo.toml --target-dir "$d/branch-target"
for board in city-rabbits city-no-rabbits lilypad-rats festival-spells tumbler-tokens tumbler-distinct gossip-hits pantry-counters; do
echo "$board"
perl -e 'alarm 285; exec @ARGV' -- "$d/branch-target/release/examples/bench_states" "$board" > "$d/$board.jsonl" || echo FAILED
done
