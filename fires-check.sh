set -eu
native() {
  /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1 RUSTC_WRAPPER=sccache RAYON_NUM_THREADS=2 "$@"
}
native cargo fmt --manifest-path managym/Cargo.toml --all -- --check
native cargo build --manifest-path managym/Cargo.toml --release --features benchmark --example bench_states
native perl -e 'alarm 285; exec @ARGV' -- managym/target/release/examples/bench_states fires-hand fires-lands --sizes 4,8,16,24,32 --layers actions > .lf/scratch/optimized.jsonl
tail -1 .lf/scratch/optimized.jsonl
test "$(tail -1 .lf/scratch/optimized.jsonl)" = "$(tail -1 .lf/scratch/measured.jsonl)"
native cargo build --manifest-path managym/Cargo.toml --release --example bench_steps --example bench_search
for name in steps search; do
native perl -e 'alarm 285; exec @ARGV' -- /usr/bin/time -l managym/target/release/examples/bench_$name >.lf/scratch/optimized-$name.log 2>&1
grep 'instructions retired' .lf/scratch/optimized-$name.log
done
native sh .lf/scratch/optimized-profile.sh
