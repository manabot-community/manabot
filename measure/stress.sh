set -eu
d=.lf/scratch/measure
export CARGO_BUILD_JOBS=2 RUSTC_WRAPPER=sccache
/usr/bin/lockf -k /tmp/manabot-cube-native.lock /usr/bin/lockf -k /tmp/manabot-native-build.lock cargo run --jobs 1 --release --features benchmark --example bench_states --manifest-path managym/Cargo.toml -- --sizes 4,8,16 --layers actions,step,observe woe-sewer woe-yenna woe-will woe-talion woe-colony >$d/states.jsonl
managym/target/release/examples/bench_states --sizes 4,8,16,32 --layers actions,step woe-yenna woe-will >$d/extended.jsonl
