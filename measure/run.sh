set -eu
d=$PWD/.lf/scratch/measure
export CARGO_BUILD_JOBS=2 RUSTC_WRAPPER=sccache
for v in head base; do
m=managym
if [ "$v" = base ]; then m=$d/base/managym; fi
/usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock cargo build --jobs 1 --release --manifest-path $m/Cargo.toml --example bench_steps --example bench_search
for b in bench_steps bench_search; do
/usr/bin/time -l $m/target/release/examples/$b >$d/$v-$b.log 2>&1
done
done
