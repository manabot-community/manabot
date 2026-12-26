. .lf/scratch/perf/measure/native.sh
q="$p/routes"
for n in 4 8; do
 for side in before after repeat_after repeat_before; do
   case "$side" in *before) dir="$p/descriptions";; *) dir="$q";; esac
   native /usr/bin/time -l "$dir/granted" "$n" 256 >"$q/$side.$n.granted.out" 2>"$q/$side.$n.granted.time"
   echo "$side granted $n"
   grep -E 'instructions retired|real ' "$q/$side.$n.granted.time"
 done
done
for side in after before; do
   case "$side" in before) dir="$p/descriptions";; after) dir="$q";; esac
   native /usr/bin/time -l "$dir/bench_steps" >"$q/reverse.$side.steps.jsonl" 2>"$q/reverse.$side.steps.time"
done
