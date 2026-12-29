source .lf/scratch/perf.sh
native cargo build --release --features benchmark --example bench_states --manifest-path managym/Cargo.toml >"$d/stress.build" 2>&1
for name in job grift carnage round;do
measure cargo run --release --features benchmark --example bench_states --manifest-path managym/Cargo.toml -- otj-$name --sizes 4,8,16 "$@" >"$d/$name.jsonl" 2>"$d/$name.err" || head -12 "$d/$name.err"
done
