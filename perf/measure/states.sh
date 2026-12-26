set -eu
p="$PWD/.lf/scratch/perf/measure"
native() { /usr/bin/lockf -k /tmp/manabot-local-native.lock env CARGO_BUILD_JOBS=2 /usr/bin/lockf -k /tmp/manabot-native-build.lock "$@"; }
set -- delirium-modes parting-targets clobbering-targets agony-targets malfunction-targets waltz-deaths emergence-payment say-its-name --sizes 4,8,16
native cargo run --release --locked --features benchmark --example bench_states --manifest-path managym/Cargo.toml -- "$@" >"$p/states.jsonl" 2>"$p/states.build" || { tail -20 "$p/states.build";exit 1; }
native /usr/bin/time -l managym/target/release/examples/bench_states "$@" --allocations >"$p/alloc.jsonl" 2>"$p/alloc.time"
native /usr/bin/time -l managym/target/release/examples/bench_states waltz-deaths --sizes 4,8,16 --layers step,actions,search >"$p/focus.jsonl" 2>"$p/focus.time"
for f in states alloc focus; do wc -l "$p/$f.jsonl"; tail -1 "$p/$f.jsonl"; done
