source .lf/scratch/profile.sh
native cargo build --release --features benchmark --example bench_states --manifest-path managym/Cargo.toml
sizes=$(printf '64,%.0s' {1..15})64
for tag in before1 after1 after2 before2; do
case "$tag" in before*) bin="$d/forms_states";; after*) bin="$b/bench_states";; esac
measure "$bin" otj-round --sizes "$sizes" --layers step >"$d/live-$tag.jsonl" 2>"$d/live-$tag.err"
done
profile live-round 5 "$b/bench_states" otj-round --sizes "$sizes" --layers step
