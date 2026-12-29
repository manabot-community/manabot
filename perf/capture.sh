set -eu
label=$1
shift
out=.lf/scratch/perf/$label
"$@" >"$out.run" 2>&1 &
pid=$!
sample "$pid" 5 1 -file "$out.sample" || echo sample-failed
wait "$pid"
