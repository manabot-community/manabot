set -eu
d="$PWD/.lf/scratch/perf/measure"
export CARGO_BUILD_JOBS=2 RAYON_NUM_THREADS=1
for r in head base; do
  path=$PWD
  if [ "$r" = base ]; then path="$d/base"; fi
  /usr/bin/lockf -k /tmp/manabot-native-build.lock cargo build --locked --release --example bench_steps --example bench_search --manifest-path "$path/managym/Cargo.toml" --target-dir "$path/managym/target" >"$d/$r/build.log" 2>&1 || { tail -30 "$d/$r/build.log"; exit 1; }
  tail -7 "$d/$r/build.log"
  for bench in bench_steps bench_search; do
    cp "$path/managym/target/release/examples/$bench" "$d/$r/$bench"
    shasum -a 256 "$d/$r/$bench"
  done
done
