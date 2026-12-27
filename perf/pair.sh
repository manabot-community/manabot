set -eu
d=$PWD/.lf/scratch/perf
export CARGO_BUILD_JOBS=2 CARGO_TARGET_DIR=$PWD/managym/target
for v in base head; do
m=managym
if [ "$v" = base ]; then m=$d/base/managym; fi
/usr/bin/lockf -k /tmp/manabot-native-build.lock cargo build --release --manifest-path $m/Cargo.toml --example bench_steps --example bench_search
for b in bench_steps bench_search; do
cp $CARGO_TARGET_DIR/release/examples/$b $d/$v-$b
/usr/bin/time -l $d/$v-$b >$d/$v-$b.log 2>&1
done
done
