set -e
p="$PWD/.lf/scratch/perf"
export CARGO_TARGET_DIR="$PWD/managym/target"
for rev in head base; do
if [ "$rev" = base ]; then git archive 0d8c52757 managym | tar -xf - -C "$p/base"; cd "$p/base"; fi
/usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1 RUSTC_WRAPPER=sccache RAYON_NUM_THREADS=2 cargo build --release --manifest-path managym/Cargo.toml --example bench_steps --example bench_search
for b in steps search; do
cp "$CARGO_TARGET_DIR/release/examples/bench_$b" "$p/$rev-$b"
/usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1 RUSTC_WRAPPER=sccache RAYON_NUM_THREADS=2 perl -e 'alarm 285; exec @ARGV' -- /usr/bin/time -l "$p/$rev-$b" > "$p/$rev-$b.log" 2>&1
done
done
