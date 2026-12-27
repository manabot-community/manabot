set -eu
export CARGO_BUILD_JOBS=2
/usr/bin/lockf -k /tmp/manabot-native-build.lock cargo run --release --features benchmark --example bench_states --manifest-path managym/Cargo.toml -- --sizes 4,8,16 --layers actions,step,observe woe-sewer woe-yenna woe-will woe-talion woe-colony >.lf/scratch/perf/states.jsonl
