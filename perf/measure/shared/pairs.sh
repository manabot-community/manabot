. .lf/scratch/perf/measure/native.sh
q="$p/shared"
for workload in "$@"; do
 case "$workload" in
   steps|search) set -- bench_$workload;;
   *) set -- granted "$workload" 256;;
 esac
 for side in before after repeat_after repeat_before; do
   case "$side" in *before) dir="$p/timing";; *) dir="$q";; esac
   native /usr/bin/time -l "$dir/$1" ${2+"$2"} ${3+"$3"} >"$q/$side.$workload.jsonl" 2>"$q/$side.$workload.time"
   echo "$side $workload"
   grep -E 'instructions retired|real ' "$q/$side.$workload.time"
 done
done
