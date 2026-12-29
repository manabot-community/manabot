source .lf/scratch/profile.sh
sizes=$(printf '64,%.0s' {1..15})64
for tag in before1 after1 after2 before2; do
case "$tag" in before*) bin="$d/before_states";; after*) bin="$b/bench_states";; esac
measure "$bin" otj-round --sizes "$sizes" --layers step >"$d/$tag.jsonl" 2>"$d/$tag.err"
done
measure "$b/bench_states" otj-round otj-round-plain otj-carnage otj-job --sizes 4,8,16,32,64 --layers step >"$d/forms.jsonl" 2>"$d/forms.err"
profile forms-round 5 "$b/bench_states" otj-round --sizes "$sizes" --layers step
