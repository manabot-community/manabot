set -eu
d=$PWD/.lf/scratch/perf
build_examples() {
 /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1 RUSTC_WRAPPER=sccache cargo build --release --manifest-path managym/Cargo.toml --target-dir "$d/batch-target" "$@"
}
build_examples --features benchmark --example bench_states
cp "$d/batch-target/release/examples/bench_states" "$d/helper-states"
(
 cd "$d"
 sed "s|./branch-target/release/examples/bench_states|/usr/bin/time','-l','./helper-states|;s/f'rats/f'helper-rats/" rats.py > helper-rats.py
 uv run --no-project --no-sync --offline python helper-rats.py 2>helper-time.log
 tail -qn1 helper-rats?.ndjson | sort | uniq -c
 sizes=$(jot -s, 61 4)
 ./helper-states lilypad-rats --sizes "$sizes,$sizes,$sizes,$sizes,$sizes" --layers actions,step,clone >helper-profile.ndjson &
 pid=$!
 /usr/bin/sample "$pid" 1 1 -file helper.sample || true
 wait "$pid"
)
