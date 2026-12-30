set -e
locked() { /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1 RUSTC_WRAPPER=sccache "$@"; }
for side in head base; do
  dir=managym
  if [ "$side" = base ]; then
    dir=.lf/scratch/perf-base/managym
    locked cargo build --release --manifest-path "$dir/Cargo.toml" --example bench_steps --example bench_search >.lf/scratch/perf-base.log 2>&1
  fi
  for bench in steps search; do
    locked /usr/bin/time -l "$dir/target/release/examples/bench_$bench" >.lf/scratch/$side-$bench.log 2>&1
  done
done
