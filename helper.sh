set -eu
d=$PWD/.lf/scratch/perf
/usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1 RUSTC_WRAPPER=sccache cargo build --release --manifest-path managym/Cargo.toml --target-dir "$d/batch-target" --example bench_steps --example bench_search
for name in steps search; do
 cp "$d/batch-target/release/examples/bench_$name" "$d/helper-$name"
 /usr/bin/time -l "$d/helper-$name" >"$d/helper-$name.log" 2>&1
 grep 'instructions retired' "$d/helper-$name.log"
done
