set -eu
d=$PWD/.lf/scratch/perf
mkdir -p "$d"
build() {
 /usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock env CARGO_BUILD_JOBS=1 RUSTC_WRAPPER=sccache cargo build --release --manifest-path "$1/managym/Cargo.toml" --target-dir "$d/target" --example bench_steps --example bench_search
}
git archive 27fa9e8f3 content | tar -x -C "$d"
for version in base head; do
 if [ "$version" = base ]; then build "$d"; else build "$PWD"; fi
 for name in steps search; do
 cp "$d/target/release/examples/bench_$name" "$d/$version-$name"
 /usr/bin/time -l "$d/$version-$name" >"$d/$version-$name.log" 2>&1
 done
done
