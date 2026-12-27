set -eu
d=$PWD/.lf/scratch/perf
build_examples() {
 /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1 RUSTC_WRAPPER=sccache cargo build --release --manifest-path managym/Cargo.toml --target-dir "$d/batch-target" "$@"
}
build_examples --features benchmark --example bench_states
cp "$d/batch-target/release/examples/bench_states" "$d/batch-states"
(
 cd "$d"
 sed "s|./branch-target/release/examples/bench_states|/usr/bin/time','-l','./batch-states|;s/f'rats/f'batch-rats/" rats.py > batch-rats.py
 uv run --no-project --no-sync --offline python batch-rats.py 2>batch-time.log
 tail -qn1 batch-rats?.ndjson | sort | uniq -c
 sizes=$(jot -s, 61 4)
 ./batch-states lilypad-rats --sizes "$sizes" --layers actions,step,clone >batch-profile.ndjson &
 pid=$!
 /usr/bin/sample "$pid" 1 1 -file batch.sample || true
 wait "$pid"
)
build_examples --example bench_steps --example bench_search
for name in steps search; do
 cp "$d/batch-target/release/examples/bench_$name" "$d/batch-$name"
 /usr/bin/time -l "$d/batch-$name" >"$d/batch-$name.log" 2>&1
 grep 'instructions retired' "$d/batch-$name.log"
done
